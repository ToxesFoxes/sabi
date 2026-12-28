use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use mmd_format::pmx::{self, FrameItem, IndexSizePolicy, Issue, Pmx, Section, Severity, Skinning, Toon, VersionPolicy, WriteOptions};

const USAGE: &str = "\
sabi-cli — утилита для моделей PMX

  sabi-cli info <файл>               сведения о модели
  sabi-cli check <файл>              проверка целостности и наличия файлов текстур
  sabi-cli list <файл> <раздел>      список объектов; разделы: textures, materials, bones,
                                     morphs, frames, bodies, joints
  sabi-cli roundtrip <файл|папка>...
                                     прочитать, записать и сравнить байты с исходным файлом
                                     (PMX, PMD и VMD)
  sabi-cli convert <откуда> <куда>   перевести модель в другой формат: PMX, PMD, OBJ или X —
                                     по расширению файла
  sabi-cli fix <откуда> <куда>       исправить всё, что нашла проверка и что чинится без человека
  sabi-cli script <плагин.rhai> <откуда> <куда>
                                     выполнить сценарий над моделью
  sabi-cli vmd <движение.vmd> [модель]
                                     сведения о движении; с моделью — подойдёт ли оно ей
  sabi-cli resave <откуда> <куда> [--minimal-indices] [--auto-version]
                                     пересохранить модель
  sabi-cli fix-frames <откуда> <куда> [--remove-empty]
                                     почистить рамки отображения: убрать повторы и лишние
                                     системные рамки; с ключом — ещё и пустые рамки
  sabi-cli clean <откуда> <куда>     авточистка: тела-дубли, бесполезные соединения, вершины без граней,
                                     лишние записи в рамках — всё, что убирается без последствий
  sabi-cli merge <основная> <добавляемая> <куда> [--keep-bones] [--keep-morphs] [--scale N] [--offset x,y,z]
                                     добавить к модели содержимое другой: одежду, причёску, аксессуар
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("Sabi {} ({})", env!("CARGO_PKG_VERSION"), option_env!("PMX_BUILD").unwrap_or("сборка разработчика"));
            Ok(true)
        }
        Some("info") if args.len() == 2 => info(Path::new(&args[1])),
        Some("check") if args.len() == 2 => check(Path::new(&args[1])),
        Some("list") if args.len() == 3 => list(Path::new(&args[1]), &args[2]),
        Some("roundtrip") if args.len() >= 2 => roundtrip(&args[1..]),
        Some("resave") if args.len() >= 3 => resave(&args[1..]),
        Some("fix-frames") if args.len() >= 3 => fix_frames(&args[1..]),
        Some("convert") if args.len() == 3 => convert(Path::new(&args[1]), &args[2]),
        Some("fix") if args.len() == 3 => fix(Path::new(&args[1]), &args[2]),
        Some("script") if args.len() == 4 => script(Path::new(&args[1]), Path::new(&args[2]), &args[3]),
        Some("merge") if args.len() >= 4 => merge(&args[1..]),
        Some("clean") if args.len() == 3 => clean(Path::new(&args[1]), &args[2]),
        Some("vmd") if args.len() == 2 || args.len() == 3 => motion(Path::new(&args[1]), args.get(2).map(Path::new)),
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ошибка: {e}");
            ExitCode::from(1)
        }
    }
}

type CliResult = Result<bool, Box<dyn std::error::Error>>;

/// Прочитать модель PMX или PMD. Модель PMD попадает в память переведённой в PMX.
fn load(path: &Path) -> Result<Pmx, Box<dyn std::error::Error>> {
    let opened = mmd_format::open_model(path)?;
    if opened.format != mmd_format::ModelFormat::Pmx {
        eprintln!("замечание: файл в формате {}, показан перевод в PMX", opened.format.name());
    }
    for note in &opened.notes {
        eprintln!("замечание: {note}");
    }
    Ok(opened.pmx)
}

/// Прочитать файл и записать его обратно в том же формате.
/// Возвращает записанные байты и число замечаний при чтении.
fn rewrite(original: &[u8]) -> Result<(Vec<u8>, usize), Box<dyn std::error::Error>> {
    if mmd_format::vmd::is_vmd(original) {
        Ok((mmd_format::vmd::Vmd::from_bytes(original)?.to_bytes(), 0))
    } else if original.starts_with(b"Polygon Movie maker") {
        Ok((mmd_format::pmm::Pmm::from_bytes(original)?.to_bytes(), 0))
    } else if mmd_format::pmd::is_pmd(original) {
        Ok((mmd_format::pmd::Pmd::from_bytes(original)?.to_bytes(), 0))
    } else {
        let (model, warnings) = Pmx::from_bytes_with_warnings(original)?;
        Ok((model.to_bytes()?, warnings.len()))
    }
}

fn info(path: &Path) -> CliResult {
    let m = load(path)?;
    let h = &m.header;
    println!("Файл:        {}", path.display());
    println!("Версия:      PMX {:.1}, строки {:?}, доп. UV: {}", h.version, h.encoding, h.additional_uv_count);
    let s = h.index_sizes;
    println!(
        "Индексы:     вершина {}, текстура {}, материал {}, кость {}, морф {}, тело {} (байт)",
        s.vertex as u8, s.texture as u8, s.material as u8, s.bone as u8, s.morph as u8, s.rigid_body as u8
    );
    println!("Имя:         {} / {}", m.info.name, m.info.name_en);
    let mut by_kind = [0usize; 5];
    for v in &m.vertices {
        by_kind[match v.skinning {
            Skinning::Bdef1 { .. } => 0,
            Skinning::Bdef2 { .. } => 1,
            Skinning::Bdef4 { .. } => 2,
            Skinning::Sdef { .. } => 3,
            Skinning::Qdef { .. } => 4,
        }] += 1;
    }
    println!(
        "Вершины:     {} (BDEF1 {}, BDEF2 {}, BDEF4 {}, SDEF {}, QDEF {})",
        m.vertices.len(),
        by_kind[0],
        by_kind[1],
        by_kind[2],
        by_kind[3],
        by_kind[4]
    );
    println!("Треугольн.:  {}", m.triangle_count());
    println!("Текстуры:    {}", m.textures.len());
    println!("Материалы:   {}", m.materials.len());
    println!("Кости:       {}", m.bones.len());
    println!("Морфы:       {}", m.morphs.len());
    println!("Рамки:       {}", m.display_frames.len());
    println!("Тв. тела:    {}", m.rigid_bodies.len());
    println!("Соединения:  {}", m.joints.len());
    println!("Мягкие тела: {}", m.soft_bodies.len());
    if !m.trailing.is_empty() {
        println!("Хвост:       {} байт после данных модели", m.trailing.len());
    }
    Ok(true)
}

/// Проверки, которым нужен диск: существуют ли файлы текстур рядом с моделью.
fn check_texture_files(model_path: &Path, m: &Pmx) -> Vec<Issue> {
    let dir = model_path.parent().unwrap_or(Path::new("."));
    let mut used = vec![false; m.textures.len()];
    for mat in &m.materials {
        let toon = if let Toon::Texture(t) = mat.toon { t } else { -1 };
        for index in [mat.texture, mat.sphere, toon] {
            if let Some(u) = usize::try_from(index).ok().and_then(|i| used.get_mut(i)) {
                *u = true;
            }
        }
    }
    let mut out = Vec::new();
    for (i, tex) in m.textures.iter().enumerate() {
        let relative: PathBuf = tex.split(['\\', '/']).collect();
        let (severity, code, message) = if !used[i] {
            (Severity::Info, "texture.unused", format!("«{tex}» не используется ни одним материалом"))
        } else if tex.is_empty() {
            (Severity::Warning, "texture.empty_path", "пустой путь к текстуре".to_owned())
        } else if !dir.join(&relative).is_file() {
            (Severity::Warning, "texture.file_missing", format!("файл «{tex}» не найден рядом с моделью"))
        } else {
            continue;
        };
        out.push(Issue { severity, code, section: Section::Textures, index: Some(i), message });
    }
    out
}

fn check(path: &Path) -> CliResult {
    let m = load(path)?;
    let mut issues = pmx::check(&m);
    issues.extend(check_texture_files(path, &m));
    issues.sort_by_key(|issue| std::cmp::Reverse(issue.severity));
    for i in &issues {
        println!("{i}");
    }
    let count = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
    let errors = count(Severity::Error);
    println!("Итого: ошибок {errors}, предупреждений {}, заметок {}", count(Severity::Warning), count(Severity::Info));
    Ok(errors == 0)
}

fn list(path: &Path, section: &str) -> CliResult {
    let m = load(path)?;
    let bone = |i: i32| usize::try_from(i).ok().and_then(|i| m.bones.get(i)).map_or("—", |b| b.name.as_str());
    let body = |i: i32| usize::try_from(i).ok().and_then(|i| m.rigid_bodies.get(i)).map_or("—", |b| b.name.as_str());
    match section {
        "textures" => {
            for (i, t) in m.textures.iter().enumerate() {
                println!("{i:>4}  {t}");
            }
        }
        "materials" => {
            for (i, x) in m.materials.iter().enumerate() {
                println!(
                    "{i:>4}  {:<28} граней {:>7}  текстура {:>3}  сфера {:>3}  toon {:?}",
                    x.name,
                    x.index_count / 3,
                    x.texture,
                    x.sphere,
                    x.toon
                );
            }
        }
        "bones" => {
            for (i, x) in m.bones.iter().enumerate() {
                println!("{i:>4}  {:<28} родитель {:<20} слой {}  {:?}", x.name, bone(x.parent), x.layer, x.flags);
            }
        }
        "morphs" => {
            for (i, x) in m.morphs.iter().enumerate() {
                println!("{i:>4}  {:<28} {:<14} смещений {:>6}  панель {:?}", x.name, x.offsets.kind_name(), x.offsets.len(), x.panel);
            }
        }
        "frames" => {
            for (i, x) in m.display_frames.iter().enumerate() {
                let bones = x.items.iter().filter(|it| matches!(it, FrameItem::Bone(_))).count();
                let system = if x.special { "системная" } else { "" };
                println!("{i:>4}  {:<28} / {:<16} костей {bones:>4}  морфов {:>4}  {system}", x.name, x.name_en, x.items.len() - bones);
            }
        }
        "bodies" => {
            for (i, x) in m.rigid_bodies.iter().enumerate() {
                println!("{i:>4}  {:<28} кость {:<20} группа {:>2}  {:?} {:?}", x.name, bone(x.bone), x.group, x.shape, x.mode);
            }
        }
        "joints" => {
            for (i, x) in m.joints.iter().enumerate() {
                println!("{i:>4}  {:<28} {} ↔ {}  {:?}", x.name, body(x.body_a), body(x.body_b), x.kind);
            }
        }
        other => return Err(format!("неизвестный раздел «{other}»").into()),
    }
    Ok(true)
}

fn collect(path: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let p = entry?.path();
            if p.is_dir() && p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            collect(&p, out)?;
        }
    } else if path.extension().is_some_and(|e| ["pmx", "pmd", "vmd", "pmm"].iter().any(|known| e.eq_ignore_ascii_case(known))) {
        out.push(path.to_owned());
    }
    Ok(())
}

fn roundtrip(paths: &[String]) -> CliResult {
    let mut files = Vec::new();
    for p in paths {
        let p = Path::new(p);
        if p.is_file() {
            files.push(p.to_owned());
        } else {
            collect(p, &mut files)?;
        }
    }
    files.sort();
    let mut ok = true;
    for f in &files {
        let original = fs::read(f)?;
        let started = Instant::now();
        let (written, warnings) = match rewrite(&original) {
            Ok(result) => result,
            Err(e) => {
                println!("ПРОПУСК  {}: {e}", f.display());
                continue;
            }
        };
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        if written == original {
            let note = if warnings == 0 { String::new() } else { format!(", замечаний при чтении: {warnings}") };
            println!("СОВПАЛО  {} ({} байт, чтение и запись {elapsed:.1} мс{note})", f.display(), original.len());
        } else {
            ok = false;
            let at = original.iter().zip(&written).position(|(a, b)| a != b).unwrap_or(original.len().min(written.len()));
            println!(
                "РАЗЛИЧИЕ {}: первое расхождение по смещению 0x{at:X}, было {} байт, стало {}",
                f.display(),
                original.len(),
                written.len()
            );
        }
    }
    println!("Файлов: {}", files.len());
    Ok(ok && !files.is_empty())
}

fn resave(args: &[String]) -> CliResult {
    let mut options = WriteOptions::default();
    let mut paths = Vec::new();
    for a in args {
        match a.as_str() {
            "--minimal-indices" => options.index_sizes = IndexSizePolicy::Minimal,
            "--auto-version" => options.version = VersionPolicy::Auto,
            other if other.starts_with("--") => return Err(format!("неизвестный параметр {other}").into()),
            other => paths.push(other),
        }
    }
    let &[from, to] = paths.as_slice() else {
        return Err("нужно указать два пути: откуда и куда".into());
    };
    let m = load(Path::new(from))?;
    m.save_with(to, &options)?;
    println!("Сохранено: {to}");
    Ok(true)
}

fn fix_frames(args: &[String]) -> CliResult {
    let remove_empty = args.iter().any(|a| a == "--remove-empty");
    let paths: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let &[from, to] = paths.as_slice() else {
        return Err("нужно указать два пути: откуда и куда".into());
    };
    let mut model = load(Path::new(from))?;
    let report = pmx_doc::frames::clean(&mut model);
    println!("Рамки: {report}");
    if remove_empty {
        println!("Удалено пустых рамок: {}", pmx_doc::frames::remove_empty(&mut model));
    }
    // Запись через документ: если на месте назначения уже есть файл, рядом останется его копия.
    pmx_doc::Document::new(model, None).save_as(to)?;
    println!("Сохранено: {to}");
    Ok(true)
}

/// Убрать из модели мусор, удаление которого не меняет её вида и поведения.
fn clean(from: &Path, to: &str) -> CliResult {
    let mut model = load(from)?;
    let report = pmx_doc::cleanup::auto(&mut model);
    if report.is_noop() {
        println!("Чистить нечего: такого мусора в модели нет.");
    }
    for line in report.lines() {
        println!("{line}");
    }
    pmx_doc::Document::new(model, None).save_as(to)?;
    println!("Сохранено: {to}");
    Ok(true)
}

/// Добавить к одной модели содержимое другой и записать результат третьим файлом.
fn merge(args: &[String]) -> CliResult {
    use pmx_doc::merge::{self, MergeOptions};
    let mut options = MergeOptions::default();
    let mut paths = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--keep-bones" => options.merge_bones = false,
            "--keep-morphs" => options.merge_morphs = false,
            "--scale" => options.scale = rest.next().and_then(|v| v.parse().ok()).ok_or("после --scale нужно число")?,
            "--offset" => {
                let numbers: Vec<f32> =
                    rest.next().map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect()).unwrap_or_default();
                let &[x, y, z] = numbers.as_slice() else {
                    return Err("после --offset нужны три числа через запятую: x,y,z".into());
                };
                options.offset = [x, y, z];
            }
            _ => paths.push(arg),
        }
    }
    let &[base, extra, to] = paths.as_slice() else {
        return Err("нужно указать три пути: основная модель, добавляемая и куда записать".into());
    };
    let (base, extra, to) = (Path::new(base), Path::new(extra), Path::new(to));
    let full = |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let folder = |path: &Path| full(path).parent().map(Path::to_owned).unwrap_or_default();
    let mut model = load(base)?;
    // Результат может лечь в другую папку: пути текстур основной модели тоже должны вести к прежним файлам.
    for texture in &mut model.textures {
        *texture = merge::rebase_texture(texture, &folder(base), &folder(to));
    }
    options.source_dir = Some(folder(extra));
    options.target_dir = Some(folder(to));
    let report = merge::append(&mut model, &load(extra)?, &options);
    println!("Добавлено: {report}");
    println!(
        "Текстур новых {}, общих с основной моделью {}; рамок новых {}",
        report.textures_added, report.textures_shared, report.frames_added
    );
    for note in &report.notes {
        println!("Замечание: {note}");
    }
    pmx_doc::Document::new(model, None).save_as(to)?;
    println!("Сохранено: {}", to.display());
    Ok(true)
}

fn convert(from: &Path, to: &str) -> CliResult {
    let model = load(from)?;
    let path = Path::new(to);
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut lost = Vec::new();
    let files = match extension.as_str() {
        // Запись через документ: если на месте назначения уже есть файл, рядом останется его копия.
        "pmx" => return save(model, to),
        "pmd" => {
            let (pmd, notes) = mmd_format::pmd::from_pmx(&model)?;
            lost = notes;
            vec![(path.to_owned(), pmd.to_bytes())]
        }
        "obj" => {
            let library = path.with_extension("mtl");
            let name = library.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let (obj, mtl) = mmd_format::obj::write(&model, &name);
            vec![(path.to_owned(), obj.into()), (library, mtl.into())]
        }
        "x" => vec![(path.to_owned(), mmd_format::xfile::write(&model, 1.0 / mmd_format::xfile::ACCESSORY_SCALE))],
        other => return Err(format!("неизвестный формат «{other}»: можно pmx, pmd, obj, x").into()),
    };
    if let Some((taken, _)) = files.iter().find(|(file, _)| file.exists()) {
        return Err(format!("файл {} уже есть, перезаписывать не стал", taken.display()).into());
    }
    for (file, bytes) in files {
        fs::write(&file, bytes)?;
        println!("Записано: {}", file.display());
    }
    if !lost.is_empty() {
        println!("В этот формат поместилось не всё:");
        lost.iter().for_each(|line| println!("  {line}"));
    }
    Ok(true)
}

fn save(model: Pmx, to: &str) -> CliResult {
    pmx_doc::Document::new(model, None).save_as(to)?;
    println!("Сохранено: {to}");
    Ok(true)
}

fn fix(from: &Path, to: &str) -> CliResult {
    let mut model = load(from)?;
    let fixed = pmx_doc::assist::fix_all(&mut model);
    println!("Исправлено видов замечаний: {}", fixed.len());
    fixed.iter().for_each(|code| println!("  {code}"));
    save(model, to)
}

fn script(plugin: &Path, from: &Path, to: &str) -> CliResult {
    let plugin = pmx_script::describe(plugin)?;
    let folder = from.parent().map(Path::to_owned);
    let outcome = pmx_script::run(&plugin, load(from)?, Default::default(), folder.as_deref(), Default::default())?;
    outcome.log.iter().for_each(|line| println!("{line}"));
    save(outcome.pmx, to)
}

fn motion(path: &Path, model: Option<&Path>) -> CliResult {
    let vmd = mmd_format::vmd::Vmd::from_bytes(&fs::read(path)?)?;
    let count = |n: Option<usize>| n.map_or_else(|| "раздела нет".to_owned(), |n| n.to_string());
    println!("Файл:          {}", path.display());
    println!("Для модели:    {}", vmd.model_name());
    println!("Последний кадр:{:>6} ({:.1} с при 30 кадрах в секунду)", vmd.last_frame(), vmd.last_frame() as f32 / 30.0);
    println!("Ключей костей: {}", vmd.bones.len());
    println!("Ключей морфов: {}", vmd.morphs.len());
    println!("Ключей камеры: {}", count(vmd.cameras.as_ref().map(Vec::len)));
    println!("Ключей света:  {}", count(vmd.lights.as_ref().map(Vec::len)));
    println!("Ключей тени:   {}", count(vmd.shadows.as_ref().map(Vec::len)));
    println!("Ключей IK:     {}", count(vmd.ik.as_ref().map(Vec::len)));
    let Some(model) = model else { return Ok(true) };

    let pmx = load(model)?;
    let report = mmd_format::vmd::match_motion(&vmd, &pmx);
    println!();
    println!("Сверка с моделью {}:", model.display());
    let list = |title: &str, total: usize, missing: &[String]| {
        println!("  {title}: в движении {total}, из них нет в модели {}", missing.len());
        for name in missing {
            println!("    {name}");
        }
    };
    list("кости", report.bones, &report.missing_bones);
    list("морфы", report.morphs, &report.missing_morphs);
    for (what, names) in [("кости", &report.unreachable_bones), ("морфы", &report.unreachable_morphs)] {
        if !names.is_empty() {
            println!(
                "  {what} модели, к которым VMD обратиться не может (имя длиннее 15 байт Shift-JIS или не записывается в ней): {}",
                names.len()
            );
            for name in names {
                println!("    {name}");
            }
        }
    }
    Ok(report.missing_bones.is_empty() && report.missing_morphs.is_empty())
}
