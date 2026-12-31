//! Кодеки видео, установленные в Windows. Список тот же, что видят старые программы:
//! фильтры DirectShow вместе с кодеками VfW. Кадр отдаётся фильтру, сжатый забирается у него.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::rc::Rc;

use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, E_UNEXPECTED, HWND, S_FALSE, S_OK};
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::Media::DirectShow::*;
use windows::Win32::Media::MediaFoundation::{AM_MEDIA_TYPE, VIDEOINFOHEADER};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree, CoUninitialize, IMoniker,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BOOL, GUID, HRESULT, Interface, OutRef, PWSTR, Ref, Result, implement, w};

const DEVICES: GUID = GUID::from_u128(0x62BE5D10_60EB_11D0_BD3B_00A0C911CE86);
const COMPRESSORS: GUID = GUID::from_u128(0x33D9A760_90C8_11D0_BD43_00A0C911CE86);
const GRAPH: GUID = GUID::from_u128(0xE436EBB3_524F_11CE_9F53_0020AF0BA770);
const MEMORY: GUID = GUID::from_u128(0x1E651CC0_B199_11D0_8212_00C04FC32C45);
const VIDEO: GUID = GUID::from_u128(0x73646976_0000_0010_8000_00AA00389B71);
const RGB24: GUID = GUID::from_u128(0xE436EB7D_524F_11CE_9F53_0020AF0BA770);
const RGB32: GUID = GUID::from_u128(0xE436EB7E_524F_11CE_9F53_0020AF0BA770);
const INFO: GUID = GUID::from_u128(0x05589F80_C356_11CE_BF01_00AA0055595A);
/// Где в описании видео начинается описание картинки.
const PICTURE: usize = std::mem::offset_of!(VIDEOINFOHEADER, bmiHeader);

/// COM на время работы с кодеком; уже включённый остаётся как был.
struct Com(bool);

impl Com {
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

fn monikers() -> Result<Vec<(String, IMoniker)>> {
    let devices: ICreateDevEnum = unsafe { CoCreateInstance(&DEVICES, None, CLSCTX_INPROC_SERVER)? };
    let mut list = None;
    unsafe { devices.CreateClassEnumerator(&COMPRESSORS, &mut list, 0)? };
    let mut found = Vec::new();
    let Some(list) = list else { return Ok(found) };
    loop {
        let mut one = [None];
        if unsafe { list.Next(&mut one, None) } != S_OK {
            return Ok(found);
        }
        let [Some(moniker)] = one else { return Ok(found) };
        let name = || -> Result<String> {
            let bag: IPropertyBag = unsafe { moniker.BindToStorage(None, None)? };
            let mut value = VARIANT::default();
            unsafe { bag.Read(w!("FriendlyName"), &mut value, None)? };
            Ok(value.to_string())
        };
        if let Ok(name) = name() {
            found.push((name, moniker));
        }
    }
}

/// Названия кодеков в том порядке, в котором их отдаёт Windows.
pub fn names() -> Vec<String> {
    let _com = Com::new();
    monikers().map(|all| all.into_iter().map(|(name, _)| name).collect()).unwrap_or_default()
}

fn filter(name: &str) -> Result<IBaseFilter> {
    let found = monikers()?.into_iter().find(|(n, _)| n == name).ok_or(E_UNEXPECTED)?;
    unsafe { found.1.BindToObject(None, None) }
}

/// Есть ли у кодека своё окно настройки.
pub fn has_settings(name: &str) -> bool {
    let _com = Com::new();
    let ask = || -> Result<()> {
        let dialogs: IAMVfwCompressDialogs = filter(name)?.cast()?;
        unsafe { dialogs.ShowDialog(VfwCompressDialog_QueryConfig.0, HWND::default()) }
    };
    ask().is_ok()
}

/// Открыть окно настройки кодека. `state` — прежние настройки, в нём же возвращаются новые.
pub fn settings(name: &str, owner: isize, state: &mut Vec<u8>) {
    let _com = Com::new();
    let mut show = || -> Result<()> {
        let dialogs: IAMVfwCompressDialogs = filter(name)?.cast()?;
        unsafe {
            restore(&dialogs, state);
            dialogs.ShowDialog(VfwCompressDialog_Config.0, HWND(owner as *mut c_void))?;
            let mut size = 0;
            dialogs.GetState(std::ptr::null_mut(), &mut size)?;
            let mut fresh = vec![0u8; size.max(0) as usize];
            dialogs.GetState(fresh.as_mut_ptr().cast(), &mut size)?;
            *state = fresh;
        }
        Ok(())
    };
    // Отмена окна — не ошибка: остаётся прежнее.
    let _ = show();
}

unsafe fn restore(dialogs: &IAMVfwCompressDialogs, state: &[u8]) {
    if !state.is_empty() {
        let _ = unsafe { dialogs.SetState(state.as_ptr().cast(), state.len() as i32) };
    }
}

/// Запускается ли кодек вообще. Подойдёт ли он к видео, видно только в работе.
pub fn starts(name: &str) -> bool {
    let _com = Com::new();
    filter(name).is_ok()
}

/// На чём споткнулся кодек.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    /// Не запустился.
    Start,
    /// Не принял картинку такого размера.
    Input,
    /// Не отдаёт сжатое в файл AVI.
    Output,
}

/// Сжатый кадр и ключевой ли он.
pub type Packed = (Vec<u8>, bool);

/// Что кодек отдал: описание картинки и ещё не забранные кадры.
#[derive(Default)]
struct Taken {
    picture: RefCell<Vec<u8>>,
    frames: RefCell<Vec<Packed>>,
    peer: RefCell<Option<IPin>>,
}

/// Кадры разных потоков сюда не приходят: фильтр сжимает в том же вызове, что его кормит.
/// Одно и то же устройство для входа и выхода: выход только представляется кодеку.
#[implement(IPin, IMemInputPin)]
struct Pin {
    way: PIN_DIRECTION,
    /// Обёртка DMO спрашивает, чей это вход, и без хозяина не соединяется.
    owner: IBaseFilter,
    taken: Rc<Taken>,
}

#[implement(IEnumMediaTypes)]
struct NoTypes;

impl IEnumMediaTypes_Impl for NoTypes_Impl {
    fn Next(&self, _: u32, _: *mut *mut AM_MEDIA_TYPE, fetched: *mut u32) -> HRESULT {
        if !fetched.is_null() {
            unsafe { *fetched = 0 };
        }
        S_FALSE
    }
    fn Skip(&self, _: u32) -> Result<()> {
        Err(S_FALSE.into())
    }
    fn Reset(&self) -> Result<()> {
        Ok(())
    }
    fn Clone(&self) -> Result<IEnumMediaTypes> {
        Ok(NoTypes.into())
    }
}

/// Описание картинки из вида данных, если оно там есть.
unsafe fn picture(kind: *const AM_MEDIA_TYPE) -> Option<Vec<u8>> {
    let kind = unsafe { kind.as_ref()? };
    let size = kind.cbFormat as usize;
    if kind.majortype != VIDEO || kind.formattype != INFO || kind.pbFormat.is_null() || size < PICTURE + size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts(kind.pbFormat, size) }[PICTURE..].to_vec())
}

impl IPin_Impl for Pin_Impl {
    fn Connect(&self, _: Ref<IPin>, _: *const AM_MEDIA_TYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn ReceiveConnection(&self, from: Ref<IPin>, kind: *const AM_MEDIA_TYPE) -> Result<()> {
        let found = unsafe { picture(kind) }.ok_or(VFW_E_TYPE_NOT_ACCEPTED)?;
        *self.taken.picture.borrow_mut() = found;
        *self.taken.peer.borrow_mut() = from.cloned();
        Ok(())
    }
    fn Disconnect(&self) -> Result<()> {
        self.taken.peer.borrow_mut().take();
        Ok(())
    }
    fn ConnectedTo(&self) -> Result<IPin> {
        self.taken.peer.borrow().clone().ok_or_else(|| VFW_E_NOT_CONNECTED.into())
    }
    fn ConnectionMediaType(&self, _: *mut AM_MEDIA_TYPE) -> Result<()> {
        Err(VFW_E_NOT_CONNECTED.into())
    }
    fn QueryPinInfo(&self, info: *mut PIN_INFO) -> Result<()> {
        if info.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { info.write(PIN_INFO { pFilter: ManuallyDrop::new(Some(self.owner.clone())), dir: self.way, achName: [0; 128] }) };
        Ok(())
    }
    fn QueryDirection(&self) -> Result<PIN_DIRECTION> {
        Ok(self.way)
    }
    fn QueryId(&self) -> Result<PWSTR> {
        let text = unsafe { CoTaskMemAlloc(4) }.cast::<u16>();
        if text.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { (text.write(u16::from(b'1')), text.add(1).write(0)) };
        Ok(PWSTR(text))
    }
    fn QueryAccept(&self, kind: *const AM_MEDIA_TYPE) -> HRESULT {
        if unsafe { picture(kind) }.is_some() { S_OK } else { S_FALSE }
    }
    fn EnumMediaTypes(&self) -> Result<IEnumMediaTypes> {
        Ok(NoTypes.into())
    }
    fn QueryInternalConnections(&self, _: OutRef<IPin>, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EndOfStream(&self) -> Result<()> {
        Ok(())
    }
    fn BeginFlush(&self) -> Result<()> {
        Ok(())
    }
    fn EndFlush(&self) -> Result<()> {
        Ok(())
    }
    fn NewSegment(&self, _: i64, _: i64, _: f64) -> Result<()> {
        Ok(())
    }
}

impl IMemInputPin_Impl for Pin_Impl {
    fn GetAllocator(&self) -> Result<IMemAllocator> {
        // Память под сжатое кодек заводит сам.
        Err(VFW_E_NO_ALLOCATOR.into())
    }
    fn NotifyAllocator(&self, _: Ref<IMemAllocator>, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn GetAllocatorRequirements(&self) -> Result<ALLOCATOR_PROPERTIES> {
        Err(E_NOTIMPL.into())
    }
    fn Receive(&self, sample: Ref<IMediaSample>) -> Result<()> {
        let sample = sample.ok()?;
        let data = unsafe {
            let (at, size) = (sample.GetPointer()?, sample.GetActualDataLength().max(0) as usize);
            std::slice::from_raw_parts(at, size).to_vec()
        };
        let key = unsafe { sample.IsSyncPoint() } == S_OK;
        self.taken.frames.borrow_mut().push((data, key));
        Ok(())
    }
    fn ReceiveMultiple(&self, samples: *const Option<IMediaSample>, count: i32) -> Result<i32> {
        for i in 0..count.max(0) as usize {
            let sample = unsafe { &*samples.add(i) };
            self.Receive(unsafe { std::mem::transmute_copy(sample) })?;
        }
        Ok(count)
    }
    fn ReceiveCanBlock(&self) -> Result<()> {
        Err(S_FALSE.into())
    }
}

/// Работающий кодек.
pub struct Encoder {
    filter: IBaseFilter,
    pins: [IPin; 2],
    feed: IMemInputPin,
    memory: IMemAllocator,
    taken: Rc<Taken>,
    /// Байт в точке, которую кодек принимает: три или четыре.
    depth: usize,
    /// Сколько длится кадр в десятимиллионных секунды.
    step: i64,
    done: Cell<i64>,
    _graph: IFilterGraph,
    _own: [IPin; 2],
    // Отпускается последним.
    _com: Com,
}

impl Encoder {
    pub fn new(name: &str, state: &[u8], [w, h]: [u32; 2], fps: impl Into<crate::Rate>) -> std::result::Result<Self, Fault> {
        let mut fault = Fault::Start;
        Self::open(name, state, [w, h], fps.into(), &mut fault).map_err(|_| fault)
    }

    fn open(name: &str, state: &[u8], [w, h]: [u32; 2], fps: crate::Rate, fault: &mut Fault) -> Result<Self> {
        let com = Com::new();
        let filter = filter(name)?;
        if let Ok(dialogs) = filter.cast::<IAMVfwCompressDialogs>() {
            unsafe { restore(&dialogs, state) };
        }
        let graph: IFilterGraph = unsafe { CoCreateInstance(&GRAPH, None, CLSCTX_INPROC_SERVER)? };
        unsafe { graph.AddFilter(&filter, w!("codec"))? };
        let pins = pins(&filter)?;
        let step = fps.step(10_000_000) as i64;
        let taken = Rc::new(Taken::default());
        let source: IPin = Pin { way: PINDIR_OUTPUT, owner: filter.clone(), taken: Rc::default() }.into();
        let sink: IPin = Pin { way: PINDIR_INPUT, owner: filter.clone(), taken: taken.clone() }.into();
        *fault = Fault::Input;
        let mut result = Err(VFW_E_TYPE_NOT_ACCEPTED.into());
        let mut depth = 0;
        for (kind, bytes) in [(RGB24, 3), (RGB32, 4)] {
            result = connect(&source, &pins[0], kind, bytes, [w, h], step);
            depth = bytes;
            if result.is_ok() {
                break;
            }
        }
        result?;
        let feed: IMemInputPin = pins[0].cast()?;
        let size = (w as usize * depth).next_multiple_of(4) * h as usize;
        let memory = unsafe {
            let memory = feed.GetAllocator().or_else(|_| CoCreateInstance(&MEMORY, None, CLSCTX_INPROC_SERVER))?;
            memory.SetProperties(&ALLOCATOR_PROPERTIES { cBuffers: 2, cbBuffer: size as i32, cbAlign: 1, cbPrefix: 0 })?;
            feed.NotifyAllocator(&memory, false)?;
            memory
        };
        *fault = Fault::Output;
        unsafe {
            pins[1].Connect(&sink, None)?;
            filter.SetSyncSource(None)?;
            filter.Pause()?;
            filter.Run(0)?;
            memory.Commit()?;
        }
        Ok(Self { filter, pins, feed, memory, taken, depth, step, done: Cell::new(0), _graph: graph, _own: [source, sink], _com: com })
    }

    /// Описание сжатой картинки для заголовка файла (BITMAPINFOHEADER и всё, что за ним).
    pub fn picture(&self) -> Vec<u8> {
        self.taken.picture.borrow().clone()
    }

    /// Сжать кадр. Кодек может отдать его позже или сразу несколько.
    pub fn frame(&self, image: &image::RgbaImage) -> std::result::Result<Vec<Packed>, String> {
        self.push(image).map_err(|e| e.message())?;
        Ok(self.taken.frames.take())
    }

    fn push(&self, image: &image::RgbaImage) -> Result<()> {
        let width = image.width() as usize;
        let stride = (width * self.depth).next_multiple_of(4);
        let size = stride * image.height() as usize;
        let mut sample = None;
        unsafe { self.memory.GetBuffer(&mut sample, None, None, 0)? };
        let sample = sample.ok_or(E_UNEXPECTED)?;
        if (unsafe { sample.GetSize() } as usize) < size {
            return Err(E_UNEXPECTED.into());
        }
        let data = unsafe { std::slice::from_raw_parts_mut(sample.GetPointer()?, size) };
        for (row, line) in image.as_raw().chunks_exact(width * 4).rev().zip(data.chunks_exact_mut(stride)) {
            for (from, to) in row.as_chunks::<4>().0.iter().zip(line.chunks_exact_mut(self.depth)) {
                to[..3].copy_from_slice(&[from[2], from[1], from[0]]);
                if let Some(last) = to.get_mut(3) {
                    *last = 255;
                }
            }
        }
        let start = self.done.get() * self.step;
        let end = start + self.step;
        self.done.set(self.done.get() + 1);
        unsafe {
            sample.SetActualDataLength(size as i32)?;
            sample.SetTime(Some(&start), Some(&end))?;
            sample.SetSyncPoint(true)?;
            self.feed.Receive(&sample)
        }
    }

    /// Кадров больше не будет: забрать то, что кодек придержал.
    pub fn finish(self) -> Vec<Packed> {
        let _ = unsafe { self.pins[0].EndOfStream() };
        self.taken.frames.take()
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.filter.Stop();
            let _ = self.memory.Decommit();
            for pin in &self.pins {
                let _ = pin.Disconnect();
            }
        }
    }
}

/// Вход и выход фильтра.
fn pins(filter: &IBaseFilter) -> Result<[IPin; 2]> {
    let list = unsafe { filter.EnumPins()? };
    let (mut input, mut output) = (None, None);
    loop {
        let mut one = [None];
        if unsafe { list.Next(&mut one, None) } != S_OK {
            break;
        }
        let [Some(pin)] = one else { break };
        let place = if unsafe { pin.QueryDirection()? } == PINDIR_INPUT { &mut input } else { &mut output };
        place.get_or_insert(pin);
    }
    Ok([input.ok_or(E_UNEXPECTED)?, output.ok_or(E_UNEXPECTED)?])
}

/// Подключить ко входу кодека несжатую картинку.
fn connect(source: &IPin, input: &IPin, kind: GUID, bytes: usize, [w, h]: [u32; 2], step: i64) -> Result<()> {
    let size = ((w as usize * bytes).next_multiple_of(4) * h as usize) as u32;
    let info = VIDEOINFOHEADER {
        AvgTimePerFrame: step,
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: h as i32,
            biPlanes: 1,
            biBitCount: bytes as u16 * 8,
            biSizeImage: size,
            ..Default::default()
        },
        ..Default::default()
    };
    let length = size_of::<VIDEOINFOHEADER>();
    // Память выделена средствами COM: фильтр вправе переложить её к себе.
    let format = unsafe { CoTaskMemAlloc(length) }.cast::<u8>();
    if format.is_null() {
        return Err(E_POINTER.into());
    }
    unsafe { format.cast::<VIDEOINFOHEADER>().write_unaligned(info) };
    let media = AM_MEDIA_TYPE {
        majortype: VIDEO,
        subtype: kind,
        bFixedSizeSamples: true.into(),
        lSampleSize: size,
        formattype: INFO,
        cbFormat: length as u32,
        pbFormat: format,
        ..Default::default()
    };
    let result = unsafe { input.ReceiveConnection(source, &media) };
    unsafe { CoTaskMemFree(Some(format.cast())) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каждый кодек, какой есть в Windows, сжимает десять кадров. Кодеки у всех разные, поэтому
    /// отказ по размеру или устройству не ошибка, но хотя бы один должен справиться.
    #[test]
    fn codecs_of_windows_compress_frames() {
        let names = names();
        if names.is_empty() {
            return;
        }
        let mut good = 0;
        for name in &names {
            let size = [320, 240];
            let encoder = match Encoder::new(name, &[], size, 30u32) {
                Ok(encoder) => encoder,
                Err(e) => {
                    println!("{name}: {e:?}");
                    continue;
                }
            };
            let picture = encoder.picture();
            let mut frames = Vec::new();
            for i in 0..10u8 {
                let image = image::RgbaImage::from_fn(size[0], size[1], |x, y| image::Rgba([x as u8, y as u8, i * 20, 255]));
                frames.extend(encoder.frame(&image).unwrap());
            }
            frames.extend(encoder.finish());
            let total: usize = frames.iter().map(|f| f.0.len()).sum();
            println!(
                "{name}: {} кадров, {total} байт, {:?}, настройка {}",
                frames.len(),
                String::from_utf8_lossy(&picture[16..20]),
                has_settings(name)
            );
            if frames.len() == 10 && frames[0].1 {
                good += 1;
            }
        }
        assert!(good > 0, "{names:?}");
    }
}
