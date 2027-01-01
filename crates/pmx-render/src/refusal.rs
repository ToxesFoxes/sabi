//! Отказы видеокарты. Когда памяти не хватает, wgpu отдаёт негодную текстуру и сообщает об этом в стороне,
//! а дальше каждый кадр жалуется уже на неё. Здесь отказ виден сразу, и вместо него берётся что-нибудь поменьше.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::gpu::{COLOR_FORMAT, DEPTH_FORMAT, Quality, RenderTarget, SAMPLES};

/// Сколько текстур пришлось уменьшить с начала работы.
static SHRUNK: AtomicUsize = AtomicUsize::new(0);

/// Сделать что-то на видеокарте и узнать, приняла ли она это.
pub fn caught<T>(device: &wgpu::Device, make: impl FnOnce() -> T) -> Result<T, String> {
    let scopes = [wgpu::ErrorFilter::Validation, wgpu::ErrorFilter::OutOfMemory].map(|f| device.push_error_scope(f));
    let made = make();
    // Закрывать области надо в обратном порядке; ответ на настольных видеокартах готов сразу.
    let errors: Vec<_> = scopes.into_iter().rev().filter_map(|scope| pollster::block_on(scope.pop())).collect();
    match errors.into_iter().next() {
        Some(error) => Err(error.to_string()),
        None => Ok(made),
    }
}

type Describe = std::sync::Arc<dyn Fn(&wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> + Send + Sync>;

/// Без этого wgpu разрешает сглаживание только в четыре точки, даже если видеокарта умеет больше.
const MORE_SAMPLES: wgpu::Features = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
/// Грани без заливки: ими рисуется каркас сцены.
pub(crate) const HOLLOW: wgpu::Features = wgpu::Features::POLYGON_MODE_LINE;

/// То же устройство, но память берётся мелкими кусками: иначе Vulkan сразу просит по четверти гигабайта про запас,
/// а на старой видеокарте рядом ещё живут эффекты. Заодно открыто всё сглаживание, какое есть у видеокарты.
pub fn frugal(usual: Describe) -> Describe {
    std::sync::Arc::new(move |adapter| {
        let usual = usual(adapter);
        wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            required_features: usual.required_features | (adapter.features() & (MORE_SAMPLES | HOLLOW)),
            ..usual
        }
    })
}

/// Какое сглаживание держит это устройство: по скольку точек на пиксель, начиная с одной.
pub fn sample_counts(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Vec<u32> {
    if !device.features().contains(MORE_SAMPLES) {
        return vec![1, SAMPLES];
    }
    let flags = [COLOR_FORMAT, DEPTH_FORMAT].map(|format| adapter.get_texture_format_features(format).flags);
    [1, 2, 4, 8, 16].into_iter().filter(|n| flags.iter().all(|f| f.sample_count_supported(*n))).collect()
}

/// Дождаться, пока видеокарта закончит прошлые кадры и отпустит их память.
fn settle(device: &wgpu::Device) {
    let _ = device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(5)) });
}

impl RenderTarget {
    /// То же, что `with`, но при нехватке памяти или слишком большом размере кадр будет мельче,
    /// с прежними пропорциями. Ошибка — если не поместился и самый маленький.
    pub fn fitting(device: &wgpu::Device, width: u32, height: u32, quality: Quality) -> Result<Self, String> {
        let make = |w, h| caught(device, || Self::with(device, w, h, quality));
        let mut problem = match make(width, height) {
            Ok(target) => return Ok(target),
            Err(problem) => problem,
        };
        settle(device);
        for part in [1, 2, 4, 8] {
            match make((width / part).max(1), (height / part).max(1)) {
                Ok(target) => return Ok(target),
                Err(e) => problem = e,
            }
        }
        Err(problem)
    }
}

/// Подобрать уровень детализации, с которого текстура помещается в видеопамять: каждый следующий вчетверо легче.
pub(crate) fn lighter<T>(device: &wgpu::Device, levels: usize, make: impl Fn(usize) -> T) -> Option<T> {
    let mut found = caught(device, || make(0)).ok();
    if found.is_none() {
        settle(device);
        found = (0..levels).find_map(|level| {
            caught(device, || make(level)).ok().inspect(|_| {
                SHRUNK.fetch_add(usize::from(level > 0), Ordering::Relaxed);
            })
        });
    }
    found
}

/// Сколько текстур уменьшено с прошлого вопроса.
pub fn shrunk() -> usize {
    SHRUNK.swap(0, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    type Heard = Arc<Mutex<Vec<String>>>;

    /// Драйвер NVIDIA порой зависает, если одно устройство создают, пока в той же программе закрывают другое.
    static ALONE: Mutex<()> = Mutex::new(());

    /// Видеокарта, которая с `share` отдаёт только столько процентов своей памяти. Нуля просить нельзя: не создастся
    /// и само устройство, а драйвер NVIDIA на таком отказе порой зависает.
    fn device(share: Option<u8>) -> Option<(wgpu::Device, wgpu::Queue, Heard)> {
        let mut setup = wgpu::InstanceDescriptor::new_without_display_handle();
        setup.memory_budget_thresholds.for_resource_creation = share;
        let instance = wgpu::Instance::new(setup);
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).ok()?;
        let heard = Heard::default();
        let ear = heard.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| ear.lock().unwrap().push(e.to_string())));
        Some((device, queue, heard))
    }

    fn clear(device: &wgpu::Device, queue: &wgpu::Queue, target: &RenderTarget) {
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(target.attachment(wgpu::LoadOp::Clear(wgpu::Color::BLACK), wgpu::StoreOp::Store))],
            ..Default::default()
        });
        queue.submit([encoder.finish()]);
    }

    #[test]
    fn a_refused_frame_is_noticed_at_once() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let Some((device, queue, heard)) = device(Some(10)) else { return };
        let size = device.limits().max_texture_dimension_2d.min(16384);
        // Так было: о причине сказано один раз, а потом каждый кадр — о следствии.
        let broken = RenderTarget::with(&device, size, size, Quality::default());
        clear(&device, &queue, &broken);
        let said = std::mem::take(&mut *heard.lock().unwrap()).join("\n");
        if said.is_empty() {
            eprintln!("тест пропущен: драйвер не сообщает о свободной памяти");
            return;
        }
        assert!(said.contains("Memory") && said.contains("is invalid"), "{said}");

        drop(broken);
        let smaller = RenderTarget::fitting(&device, size, size, Quality::default()).unwrap();
        assert!(smaller.width < size && smaller.width == smaller.height, "{}", smaller.width);
        clear(&device, &queue, &smaller);
        assert!(heard.lock().unwrap().is_empty(), "отказ пойман, а не показан");
    }

    /// Кадр с любым сглаживанием, которое обещано, рисуется без жалоб; остальное названо негодным.
    #[test]
    fn every_promised_sample_count_works() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else { return };
        let describe = frugal(Arc::new(|_| Default::default()));
        let (device, queue) = pollster::block_on(adapter.request_device(&describe(&adapter))).unwrap();
        let counts = sample_counts(&adapter, &device);
        eprintln!("{counts:?}");
        assert!(counts.starts_with(&[1]) && counts.contains(&4));
        if adapter.features().contains(MORE_SAMPLES) {
            let own = adapter.get_texture_format_features(COLOR_FORMAT).flags;
            assert_eq!(counts.contains(&8), own.sample_count_supported(8));
        }
        for samples in counts {
            let quality = Quality { samples, ..Default::default() };
            let drawn = caught(&device, || {
                crate::Renderer::with(&device, &queue, quality);
                clear(&device, &queue, &RenderTarget::with(&device, 64, 64, quality));
            });
            assert_eq!(drawn, Ok(()), "{samples}");
        }
    }

    #[test]
    fn a_frame_too_large_becomes_smaller() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let Some((device, queue, heard)) = device(None) else { return };
        let limit = device.limits().max_texture_dimension_2d;
        let target = RenderTarget::fitting(&device, limit * 2, 64, Quality::default()).unwrap();
        assert_eq!((target.width, target.height), (limit, 32));
        clear(&device, &queue, &target);
        let level = lighter(&device, 3, |level| {
            let size = wgpu::Extent3d { width: (limit * 2) >> level, height: 1, depth_or_array_layers: 1 };
            let _ = device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            level
        });
        assert_eq!((level, shrunk()), (Some(1), 1));
        assert!(heard.lock().unwrap().is_empty());
    }
}
