//! Окна «Открыть» и «Сохранить»: что в них предлагают и какую папку показывают.

use std::path::{Path, PathBuf};

use sabi_ui::files::FileDialog;

use crate::app::App;
use crate::settings::Settings;

type Filter = (String, Vec<&'static str>);

/// Окно MMD для одного рода файлов.
struct Form {
    /// Пустое — окно называет сама Windows.
    title: &'static str,
    filters: Vec<Filter>,
    /// Под каким именем помнится папка. `None` — окно каждый раз открывается в своей.
    kept: Option<&'static str>,
    /// Папка внутри `UserFile` рядом с программой.
    own: &'static str,
}

/// «Bmp files(*.bmp)».
fn single((name, extension): (&str, &'static str)) -> Filter {
    (t!("файлы {}(*.{})", name, extension), vec![extension])
}

/// Окно прежнего вида. `None` — такого окна у MMD нет.
/// Аксессуар взамен того, которого не нашёл проект: у MMD на него окно с другим названием списка.
const LOST: &str = "потерянный аксессуар";

fn form(kind: &str, save: bool) -> Option<Form> {
    const PICTURES: [(&str, &str); 8] =
        [("Bmp", "bmp"), ("Jpeg", "jpg"), ("Png", "png"), ("Tga", "tga"), ("Dds", "dds"), ("DIB", "dib"), ("pfm", "pfm"), ("HDR", "hdr")];
    let one = |name, extension| vec![single((name, extension))];
    let (title, mut filters, kept, own) = match (kind, save) {
        ("model", false) => {
            let mut list = vec![(t!("все модели").to_owned() + "(*.pmd,*.pmx)", vec!["pmd", "pmx"])];
            list.extend([("Pmd", "pmd"), ("Pmx", "pmx")].map(single));
            (t!("открыть модель"), list, Some("model"), "Model")
        }
        // MMD пишет только PMD; PMX — наше дополнение, оно хранит модель без потерь.
        ("model", true) => {
            (t!("сохранить модель как"), [("Polygon Model", "pmd"), ("Pmx", "pmx")].map(single).into(), Some("model"), "Model")
        }
        ("accessory" | LOST, _) => {
            let name = if kind == LOST { t!("файл аксессуара") } else { t!("файлы аксессуаров") };
            let mut list = vec![(name.to_owned() + "(*.x,*.vac)", vec!["x", "vac"])];
            list.extend([("x", "x"), ("vac", "vac")].map(single));
            (t!("открыть аксессуар"), list, Some("accessory"), "Accessory")
        }
        ("video", _) => (t!("открыть AVI"), one("avi", "avi"), Some("back"), "BackGround"),
        ("back", _) => {
            let mut list = vec![(t!("все картинки").to_owned(), PICTURES.iter().map(|p| p.1).collect())];
            list.extend(PICTURES.map(single));
            (t!("открыть картинку"), list, Some("back"), "BackGround")
        }
        ("picture", _) => {
            let known: Vec<_> = PICTURES.into_iter().filter(|p| p.1 != "tga").collect();
            let mut list = vec![(t!("все виды картинок").to_owned(), known.iter().map(|p| p.1).collect())];
            list.extend(known.into_iter().map(single));
            (t!("записать картинку"), list, Some("pmm"), "")
        }
        ("видео", _) => (t!("записать AVI"), one("AVI", "avi"), Some("pmm"), ""),
        ("wav", _) => (t!("открыть WAV"), one("Wave", "wav"), Some("wav"), "Wave"),
        ("vpd", _) => {
            let title = if save { t!("сохранить позу") } else { t!("загрузить позу") };
            (title, one("Vocaloid Pose Data", "vpd"), Some("vpd"), "Pose")
        }
        ("vmd", _) => {
            let title = if save { t!("сохранить движение") } else { t!("загрузить движение") };
            (title, one("Vocaloid Motion Data", "vmd"), Some("vmd"), "Motion")
        }
        ("vsq", _) => (t!("открыть VSQ"), one("vsq", "vsq"), None, "Vsq"),
        // Окна MikuMikuEffect.
        ("effect", _) => ("", one("fx", "fx"), None, ""),
        ("emm", _) => ("", one("emm", "emm"), None, ""),
        ("emd", _) => ("", one("emd", "emd"), None, ""),
        ("oni", _) => (t!("открыть файл"), one("oni", "oni"), None, ""),
        ("pmm", _) => {
            let title = if save { t!("сохранить файл") } else { t!("открыть файл") };
            (title, one("PolygonMovieMaker", "pmm"), Some("pmm"), "")
        }
        _ => return None,
    };
    filters.push((t!("все файлы").to_owned() + "(*.*)", vec!["*"]));
    Some(Form { title, filters, kept, own })
}

impl Form {
    /// Папка, с которой окно начинает: прошлая, если велено её помнить, иначе своя.
    fn folder(&self, settings: &Settings, home: &Path) -> Option<PathBuf> {
        let last = self.kept.filter(|_| settings.same_folder).and_then(|kept| settings.folders.get(kept)).filter(|f| f.is_dir());
        last.cloned().or_else(|| Some(home.join("UserFile").join(self.own)).filter(|f| f.is_dir()))
    }

    fn dialog(&self, settings: &Settings, home: &Path) -> FileDialog {
        let mut dialog = FileDialog::new();
        if !self.title.is_empty() {
            dialog = dialog.set_title(self.title);
        }
        for (name, extensions) in &self.filters {
            dialog = dialog.add_filter(name, extensions);
        }
        match self.folder(settings, home) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }

    fn keep(&self, settings: &mut Settings, path: &Path) {
        if settings.same_folder
            && let Some(kept) = self.kept
        {
            keep(settings, kept, path);
        }
    }
}

fn keep(settings: &mut Settings, kind: &str, path: &Path) {
    if let Some(folder) = path.parent() {
        settings.folders.insert(kind.to_owned(), folder.to_owned());
    }
}

impl App {
    /// Спросить файл. Папка каждого рода файлов запоминается отдельно.
    pub(crate) fn pick(&mut self, kind: &str, title: &str, extensions: &[&str]) -> Option<PathBuf> {
        if self.headless {
            return self.answer.take();
        }
        if let Some(form) = form(kind, false).filter(|_| self.is_legacy()) {
            let path = self.begun(kind, form.dialog(&self.settings, &self.home)).pick_file()?;
            form.keep(&mut self.settings, &path);
            self.keep_mapped(kind, &path);
            return Some(path);
        }
        let mut dialog = FileDialog::new().set_title(title).add_filter(title, extensions);
        if let Some(folder) = self.settings.folders.get(kind).filter(|f| self.settings.same_folder && f.is_dir()) {
            dialog = dialog.set_directory(folder);
        }
        let path = dialog.pick_file()?;
        keep(&mut self.settings, kind, &path);
        Some(path)
    }

    /// Спросить, куда записать. Прежний вид имени не подсказывает: у MMD это поле пустое.
    pub(crate) fn pick_new(&mut self, kind: &str, title: &str, name: &str, extensions: &[&str]) -> Option<PathBuf> {
        if self.headless {
            return self.answer.take();
        }
        if let Some(form) = form(kind, true).filter(|_| self.is_legacy()) {
            let path = self.begun(kind, form.dialog(&self.settings, &self.home)).save_file()?;
            let path = named(path, form.filters[0].1[0]);
            form.keep(&mut self.settings, &path);
            self.keep_mapped(kind, &path);
            return Some(path);
        }
        let mut dialog = FileDialog::new().set_title(title).set_file_name(name);
        for extension in extensions {
            dialog = dialog.add_filter(extension.to_uppercase(), &[*extension]);
        }
        if let Some(folder) = self.settings.folders.get(kind).filter(|f| f.is_dir()) {
            dialog = dialog.set_directory(folder);
        }
        let path = named(dialog.save_file()?, extensions[0]);
        keep(&mut self.settings, kind, &path);
        Some(path)
    }

    /// Выбрать эффект. Тот, что уже стоит у всех выбранных строк, прежний вид, как MME, предлагает сразу.
    pub(crate) fn pick_effect(&mut self, common: Option<&Path>) -> Option<PathBuf> {
        if !self.headless
            && self.is_legacy()
            && let Some(common) = common
            && let Some(form) = form("effect", false)
        {
            let dialog = form.dialog(&self.settings, &self.home);
            let dialog = common.parent().filter(|f| f.is_dir()).map_or(dialog.clone(), |f| dialog.set_directory(f));
            let path = dialog.set_file_name(crate::files::name(common)).pick_file()?;
            self.keep_mapped("effect", &path);
            return Some(path);
        }
        self.pick("effect", t!("назначить эффект"), &["fx", "fxsub"])
    }

    /// Окна эффектов открываются там, где их закрыли: до выхода из программы.
    fn begun(&self, kind: &str, dialog: FileDialog) -> FileDialog {
        match self.mapped.get(kind).filter(|f| f.is_dir()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }

    fn keep_mapped(&mut self, kind: &str, path: &Path) {
        if let ("effect" | "emm" | "emd", Some(folder)) = (kind, path.parent()) {
            self.mapped.insert(kind.to_owned(), folder.to_owned());
        }
    }

    /// Указать файл вместо того, которого не нашёл проект.
    pub(crate) fn pick_missing(&mut self, accessory: bool, name: &str) -> Option<PathBuf> {
        if self.headless {
            return self.answer.take();
        }
        if accessory && self.is_legacy() {
            return self.pick(LOST, name, &[]);
        }
        let kinds: &[&str] = if accessory { &["x", "vac", "pmx", "pmd"] } else { &["pmx", "pmd"] };
        self.pick(if accessory { "accessory" } else { "model" }, name, kinds)
    }

    /// Запомнить папку файла, который бросили в окно: MMD считает его выбранным.
    pub(crate) fn keep_dropped(&mut self, kind: &str, path: &Path) {
        if let Some(form) = form(kind, false) {
            form.keep(&mut self.settings, path);
        }
    }
}

fn named(mut path: PathBuf, extension: &str) -> PathBuf {
    if path.extension().is_none() {
        path.set_extension(extension);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [&str; 14] =
        ["model", "accessory", "video", "back", "picture", "видео", "wav", "vpd", "vmd", "pmm", "vsq", "effect", "emm", "emd"];

    /// Вместо потерянного аксессуара берут только аксессуар, и ищут его там же, где обычный.
    #[test]
    fn a_lost_accessory_is_looked_for_among_accessories() {
        let (lost, usual) = (form(LOST, false).unwrap(), form("accessory", false).unwrap());
        assert_eq!((lost.title, lost.kept, lost.own), (usual.title, Some("accessory"), "Accessory"));
        assert_eq!(lost.filters[0], ("файл аксессуара(*.x,*.vac)".to_owned(), vec!["x", "vac"]));
        assert_eq!(lost.filters[1..], usual.filters[1..]);
    }

    #[test]
    fn folders_are_those_of_mmd() {
        let home = std::env::temp_dir().join(format!("sabi-picker-{}", std::process::id()));
        let own = |name: &str| home.join("UserFile").join(name);
        for name in ["Model", "BackGround", "Vsq", "last"] {
            std::fs::create_dir_all(own(name)).unwrap();
        }
        let mut settings = Settings { same_folder: false, ..Settings::default() };
        let start = |settings: &Settings, kind| form(kind, false).unwrap().folder(settings, &home);
        // Папку помнить не велено: выбор её не меняет, и каждое окно открывается в своей.
        let picked = own("last").join("a.bin");
        KINDS.iter().for_each(|kind| form(kind, false).unwrap().keep(&mut settings, &picked));
        assert!(settings.folders.is_empty());
        assert_eq!(start(&settings, "model"), Some(own("Model")));
        assert_eq!(start(&settings, "video"), Some(own("BackGround")));
        assert_eq!(start(&settings, "pmm"), Some(home.join("UserFile")));
        assert_eq!(start(&settings, "wav"), None, "папки нет — решает Windows");
        // Велено — у картинки и видео на фоне папка общая, у проекта и записи тоже, а VSQ всегда открывается в своей.
        settings.same_folder = true;
        assert_eq!(start(&settings, "back"), Some(own("BackGround")), "пока ничего не выбирали");
        for (kind, together) in [("video", "back"), ("picture", "pmm"), ("видео", "pmm")] {
            settings.folders.clear();
            form(kind, true).unwrap().keep(&mut settings, &picked);
            assert_eq!(start(&settings, together), Some(own("last")), "{kind}");
            assert_eq!(start(&settings, "model"), Some(own("Model")));
        }
        form("vsq", false).unwrap().keep(&mut settings, &picked);
        assert_eq!(start(&settings, "vsq"), Some(own("Vsq")));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn every_window_offers_all_files_last() {
        for kind in KINDS {
            for save in [false, true] {
                let form = form(kind, save).unwrap();
                assert_eq!(form.filters.last().unwrap().1, ["*"], "{kind}");
                assert!(form.filters.len() > 1 && form.filters.iter().all(|f| f.0.contains('(') || f.1.len() > 3));
            }
        }
        // Первое расширение дописывается к имени без него.
        for (kind, extension) in [("picture", "bmp"), ("model", "pmd"), ("видео", "avi"), ("pmm", "pmm")] {
            assert_eq!(named("a".into(), form(kind, true).unwrap().filters[0].1[0]), Path::new("a").with_extension(extension));
        }
        assert!(!form("picture", true).unwrap().filters[0].1.contains(&"tga"));
        assert!(form("back", false).unwrap().filters[0].1.contains(&"tga"));
        // У окон эффектов вид файлов один и тот же, что бы ни делалось, и папка в настройках не остаётся.
        for (kind, extension) in [("effect", "fx"), ("emm", "emm"), ("emd", "emd")] {
            let form = form(kind, true).unwrap();
            assert_eq!(form.filters[0], (format!("файлы {extension}(*.{extension})"), vec![extension]));
            assert_eq!((form.filters.len(), form.kept, form.own), (2, None, ""));
        }
        assert!(form("colors", false).is_none(), "окна не из MMD остаются нашими");
    }
}
