//! Документ редактора: модель, история правок и сохранение.
//!
//! Модель меняется только через [`Document::edit`]. Перед правкой документ
//! запоминает разделы, которые она затрагивает, поэтому отмена возвращает
//! ровно то состояние, что было, — без отдельного «обратного действия» для
//! каждой операции, в котором можно ошибиться.

pub mod anchors;
pub mod assist;
pub mod auto_weights;
pub mod build;
pub mod cleanup;
pub mod csv;
pub mod frames;
mod history;
pub mod lost;
pub mod material_text;
pub mod merge;
pub mod mirror_weights;
pub mod morphs;
pub mod names;
pub mod ops;
pub mod pairs;
pub mod places;
pub mod points;
pub mod primitive;
pub mod report;
mod sections;
pub mod softbody;
pub mod spread;
pub mod tags;
pub mod take;
pub mod taken;
pub mod transfer;
pub mod transform;
pub mod weights;

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use mmd_format::pmx::{Pmx, SaveError, WriteOptions};

use anchors::Anchor;
pub use history::Touched;
use history::{Entry, Saved};
pub use sections::Sections;

/// Правки одного и того же поля, идущие подряд быстрее этого, считаются одним шагом истории.
const MERGE_WINDOW: Duration = Duration::from_millis(1200);
const MAX_UNDO_STEPS: usize = 500;
const MAX_UNDO_BYTES: usize = 768 << 20;

#[derive(Debug)]
pub enum DocumentSaveError {
    /// Документ ещё ни разу не сохранялся: неизвестно, куда писать.
    NoPath,
    /// Не удалось сделать резервную копию прежнего файла; сохранение не начато.
    Backup(io::Error),
    Save(SaveError),
}

impl fmt::Display for DocumentSaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DocumentSaveError::NoPath => write!(f, "не указан файл для сохранения"),
            DocumentSaveError::Backup(e) => write!(f, "не удалось сделать резервную копию, файл не тронут: {e}"),
            DocumentSaveError::Save(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DocumentSaveError {}

pub struct Document {
    pmx: Pmx,
    anchors: Vec<Anchor>,
    path: Option<PathBuf>,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    /// Номер текущего состояния. У каждого состояния модели он свой.
    revision: u64,
    next_revision: u64,
    saved_revision: u64,
    /// Разделы, изменившиеся с последнего вызова [`Document::take_changes`].
    changes: Sections,
    /// Ключ и время последней правки, к которой можно присоединить следующую.
    merge: Option<(u64, Instant)>,
    /// Файл, для которого в этом сеансе уже сделана резервная копия.
    backed_up: Option<PathBuf>,
    /// Сколько самых старых шагов забыто, чтобы история не съела память.
    forgotten: usize,
    /// С какого числа отменённых шагов их потеря запоминается; 0 — никогда.
    keep_branches: usize,
    branch: Option<Branch>,
}

/// Отменённые шаги, которые стёрла новая правка: модель после последнего из них.
pub struct Branch {
    pub pmx: Pmx,
    /// Название последнего шага.
    pub label: String,
    /// Сколько всего шагов привело к этому состоянию.
    pub steps: usize,
}

/// Шаг истории, каким его показывают человеку.
pub struct Step<'a> {
    pub label: &'a str,
    pub at: SystemTime,
    /// Разделы, которые шаг изменил.
    pub sections: Sections,
    pub touched: &'a Touched,
    /// Какие строки правили поштучно; пусто — правили список целиком, `None` — неизвестно.
    pub rows: Option<&'a [usize]>,
    /// Правка бралась за всю модель сразу, а не за один из её списков.
    pub whole: bool,
    /// Состояние после этого шага записано в файл.
    pub saved: bool,
}

impl Document {
    pub fn new(pmx: Pmx, path: Option<PathBuf>) -> Self {
        Self {
            pmx,
            anchors: Vec::new(),
            path,
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            next_revision: 1,
            saved_revision: 0,
            changes: Sections::NONE,
            merge: None,
            backed_up: None,
            forgotten: 0,
            keep_branches: 0,
            branch: None,
        }
    }

    pub fn pmx(&self) -> &Pmx {
        &self.pmx
    }

    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// Изменить анкеры, а с ними и разделы `sections` модели. Отменяется вместе с правками модели;
    /// правки с одним `key` сливаются в один шаг, пока их не прервёт другая или `seal`.
    pub fn edit_anchors(
        &mut self,
        label: &str,
        sections: Sections,
        key: Option<u64>,
        apply: impl FnOnce(&mut Vec<Anchor>, &mut Pmx),
    ) -> bool {
        let continues = key.is_some() && self.merge.map(|(k, _)| k) == key && self.redo.is_empty();
        let entry = self.undo.last_mut().filter(|e| continues && e.merge_key == key && e.anchors.is_some());
        if entry.is_some_and(|e| e.saved.sections().contains(sections)) {
            apply(&mut self.anchors, &mut self.pmx);
            self.revision = self.fresh_revision();
            if let Some(entry) = self.undo.last_mut() {
                entry.revision_after = self.revision;
            }
            self.changes |= sections | Sections::ANCHORS;
            return true;
        }
        let old = self.anchors.clone();
        let mut new = old.clone();
        self.merge = None;
        let steps = (self.undo.len() + self.forgotten, self.revision);
        self.edit_inner(label, sections, key, |pmx| apply(&mut new, pmx));
        let edited = (self.undo.len() + self.forgotten, self.revision) != steps;
        // Правка модели сама поправила номера в прежнем списке, а новый составлен уже по ней.
        self.anchors = new;
        let changed = self.anchors != old;
        if edited {
            if let Some(entry) = self.undo.last_mut() {
                entry.anchors = Some(old);
            }
        } else if changed {
            let before = self.revision;
            self.revision = self.fresh_revision();
            self.undo.push(Entry {
                label: label.to_owned(),
                saved: Saved::default(),
                revision_before: before,
                revision_after: self.revision,
                merge_key: key,
                at: SystemTime::now(),
                touched: Touched { name: String::new(), count: 1, only: None },
                rows: None,
                whole: false,
                anchors: Some(old),
            });
            self.redo.clear();
            self.trim_history();
        }
        if edited || changed {
            self.changes |= Sections::ANCHORS;
            self.merge = key.map(|k| (k, Instant::now()));
        }
        edited || changed
    }

    /// Взять анкеры, не делая шага истории: их прочли вместе с моделью.
    pub fn set_anchors(&mut self, anchors: Vec<Anchor>) {
        self.anchors = anchors;
        self.changes |= Sections::ANCHORS;
    }

    /// Изменить то, что в историю не входит: показан ли анкер.
    pub fn show_anchors(&mut self, apply: impl FnOnce(&mut [Anchor])) {
        apply(&mut self.anchors);
        self.changes |= Sections::ANCHORS;
    }

    /// Двигать взятое, пока держат ручку: всё с одним `key` — один шаг истории.
    pub fn pull(&mut self, label: &str, taken: &taken::Taken, key: u64, pull: &taken::Pull) {
        if taken.has_anchors() {
            self.edit_anchors(label, taken.sections(), Some(key), |anchors, pmx| {
                taken.apply(pmx, pull);
                taken.apply_anchors(anchors, pull);
            });
        } else {
            self.edit_held(label, taken.sections(), key, |pmx| taken.apply(pmx, pull));
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Номер текущего состояния: меняется при любой правке, отмене и повторе.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Есть ли несохранённые изменения.
    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Какие разделы изменились с прошлого вызова. Нужно тем, кто держит
    /// производные данные (например, буферы видеокарты).
    pub fn take_changes(&mut self) -> Sections {
        std::mem::take(&mut self.changes)
    }

    /// Изменить модель. `sections` — разделы, которые `apply` может тронуть;
    /// всё остальное он менять не должен, иначе отмена это не вернёт.
    /// Если по факту ничего не изменилось, шаг в историю не попадает.
    pub fn edit<R>(&mut self, label: &str, sections: Sections, apply: impl FnOnce(&mut Pmx) -> R) -> R {
        self.merge = None;
        self.edit_inner(label, sections, None, apply)
    }

    /// То же, но подряд идущие правки с одним `key` сливаются в один шаг
    /// истории: перетаскивание ползунка или набор слова отменяются разом.
    pub fn edit_merged<R>(&mut self, label: &str, sections: Sections, key: u64, apply: impl FnOnce(&mut Pmx) -> R) -> R {
        self.edit_keyed(label, sections, key, Some(MERGE_WINDOW), apply)
    }

    /// То же, что `edit_merged`, но серия не обрывается по времени: её
    /// заканчивает только `seal` или другая правка. Для перетаскивания мышью,
    /// во время которого рука может замереть на сколько угодно.
    pub fn edit_held<R>(&mut self, label: &str, sections: Sections, key: u64, apply: impl FnOnce(&mut Pmx) -> R) -> R {
        self.edit_keyed(label, sections, key, None, apply)
    }

    fn edit_keyed<R>(
        &mut self,
        label: &str,
        sections: Sections,
        key: u64,
        window: Option<Duration>,
        apply: impl FnOnce(&mut Pmx) -> R,
    ) -> R {
        let now = Instant::now();
        let continues = self.merge.is_some_and(|(k, at)| k == key && window.is_none_or(|w| now.duration_since(at) < w))
            && self.redo.is_empty()
            && self.undo.last().is_some_and(|e| e.merge_key == Some(key) && e.saved.sections().contains(sections));
        if continues {
            let result = apply(&mut self.pmx);
            self.revision = self.fresh_revision();
            if let Some(entry) = self.undo.last_mut() {
                entry.revision_after = self.revision;
                entry.at = SystemTime::now();
            }
            self.changes |= sections;
            self.merge = Some((key, now));
            return result;
        }
        let result = self.edit_inner(label, sections, Some(key), apply);
        self.merge = Some((key, now));
        result
    }

    /// Дополнить последнюю правку: изменение попадает в тот же шаг истории и
    /// отменяется вместе с ним. Серию сливаемых правок это не обрывает. Если
    /// дополнять нечего (шаг не последний или не сохранял эти разделы),
    /// правка становится отдельным шагом `label`.
    pub fn amend<R>(&mut self, label: &str, sections: Sections, apply: impl FnOnce(&mut Pmx) -> R) -> R {
        let fits = self.redo.is_empty()
            && self.undo.last().is_some_and(|e| e.revision_after == self.revision && e.saved.sections().contains(sections));
        if !fits {
            return self.edit(label, sections, apply);
        }
        let result = apply(&mut self.pmx);
        self.revision = self.fresh_revision();
        if let Some(entry) = self.undo.last_mut() {
            entry.revision_after = self.revision;
        }
        self.changes |= sections;
        result
    }

    /// Дополнить последнюю правку, даже если она меняла другие разделы: шаг
    /// отмены остаётся один. Если шаг не последний, правка станет отдельной.
    pub fn extend(&mut self, label: &str, sections: Sections, apply: impl FnOnce(&mut Pmx)) {
        if !self.redo.is_empty() || self.undo.last().is_none_or(|e| e.revision_after != self.revision) {
            return self.edit(label, sections, apply);
        }
        let mut before = Saved::capture(&self.pmx, sections);
        apply(&mut self.pmx);
        let changed = before.differing(&self.pmx);
        before.retain(changed);
        self.revision = self.fresh_revision();
        if let Some(entry) = self.undo.last_mut() {
            entry.revision_after = self.revision;
            entry.saved.absorb(before);
        }
        self.changes |= changed;
    }

    /// Запомнить, что последняя правка досталась каждой из строк `rows` по отдельности. Без строк — что правили
    /// весь список. Прежний вид по этому решает, что выбрать после отмены.
    pub fn mark_rows(&mut self, rows: Vec<usize>) {
        if let Some(entry) = self.undo.last_mut().filter(|e| self.redo.is_empty() && e.revision_after == self.revision) {
            entry.rows = Some(rows);
        }
    }

    /// Закончить серию сливаемых правок: следующая начнёт новый шаг истории.
    pub fn seal(&mut self) {
        self.merge = None;
    }

    fn edit_inner<R>(&mut self, label: &str, sections: Sections, merge_key: Option<u64>, apply: impl FnOnce(&mut Pmx) -> R) -> R {
        let mut saved = Saved::capture(&self.pmx, sections);
        let linked = Sections::BONES.union(Sections::MATERIALS).union(Sections::VERTICES);
        let before = (!self.anchors.is_empty() && sections.intersects(linked)).then(|| anchors::Before::of(&self.pmx, &self.anchors));
        let result = apply(&mut self.pmx);
        let changed = saved.differing(&self.pmx);
        if changed.is_empty() {
            return result;
        }
        let mut old_anchors = None;
        if let Some(before) = before {
            let old = self.anchors.clone();
            before.renumber(&self.pmx, &mut self.anchors);
            old_anchors = (old != self.anchors).then_some(old);
        }
        saved.retain(changed);
        if self.keep_branches > 0 && self.redo.len() >= self.keep_branches {
            // После отмены шаги хранят то, что было после них: наложенные по порядку, они дают конец ветки.
            let mut pmx = self.pmx.clone();
            saved.put(&mut pmx);
            self.redo.iter().rev().for_each(|e| e.saved.put(&mut pmx));
            self.branch = Some(Branch { pmx, label: self.redo[0].label.clone(), steps: self.undo.len() + self.redo.len() });
        }
        let touched = Touched::between(&saved, &self.pmx);
        let revision_before = self.revision;
        self.revision = self.fresh_revision();
        self.undo.push(Entry {
            label: label.to_owned(),
            saved,
            revision_before,
            revision_after: self.revision,
            merge_key,
            at: SystemTime::now(),
            touched,
            rows: None,
            whole: sections.contains(Sections::ALL),
            anchors: old_anchors,
        });
        self.redo.clear();
        self.changes |= changed;
        self.trim_history();
        result
    }

    fn fresh_revision(&mut self) -> u64 {
        let r = self.next_revision;
        self.next_revision += 1;
        r
    }

    fn trim_history(&mut self) {
        let mut bytes: usize = self.undo.iter().map(|e| e.saved.bytes()).sum();
        while self.undo.len() > 1 && (self.undo.len() > MAX_UNDO_STEPS || bytes > MAX_UNDO_BYTES) {
            bytes -= self.undo.remove(0).saved.bytes();
            self.forgotten += 1;
        }
    }

    /// Поставить версию и число дополнительных UV, с которыми модель запишут. Это не правка: шага истории нет.
    pub fn set_format(&mut self, version: f32, additional_uv_count: u8) {
        let header = &mut self.pmx.header;
        if (header.version, header.additional_uv_count) != (version, additional_uv_count) {
            (header.version, header.additional_uv_count) = (version, additional_uv_count);
            self.changes |= Sections::HEADER;
        }
    }

    /// Сколько шагов можно отменить.
    pub fn undo_steps(&self) -> usize {
        self.undo.len()
    }

    /// Сколько отменённых шагов можно вернуть.
    pub fn redo_steps(&self) -> usize {
        self.redo.len()
    }

    /// Что будет отменено следующей командой «Отменить».
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|e| e.label.as_str())
    }

    /// Отменить последний шаг. Возвращает `false`, если отменять нечего.
    pub fn undo(&mut self) -> bool {
        self.merge = None;
        let Some(mut entry) = self.undo.pop() else { return false };
        entry.swap(&mut self.pmx, &mut self.anchors);
        self.revision = entry.revision_before;
        self.changes |= entry.sections();
        self.redo.push(entry);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.merge = None;
        let Some(mut entry) = self.redo.pop() else { return false };
        entry.swap(&mut self.pmx, &mut self.anchors);
        self.revision = entry.revision_after;
        self.changes |= entry.sections();
        self.undo.push(entry);
        true
    }

    /// Все шаги по порядку: сначала сделанные (их `undo_steps`), затем отменённые.
    pub fn steps(&self) -> impl Iterator<Item = Step<'_>> {
        self.undo.iter().chain(self.redo.iter().rev()).map(|e| Step {
            label: &e.label,
            at: e.at,
            sections: e.sections(),
            touched: &e.touched,
            rows: e.rows.as_deref(),
            whole: e.whole,
            saved: e.revision_after == self.saved_revision,
        })
    }

    /// Сколько самых старых шагов уже забыто: раньше них не вернуться.
    pub fn forgotten_steps(&self) -> usize {
        self.forgotten
    }

    /// Забыть все шаги: отменить сделанное станет нельзя, сама модель не меняется.
    pub fn clear_history(&mut self) {
        self.forgotten += self.undo.len();
        self.undo.clear();
        self.redo.clear();
        self.branch = None;
        self.merge = None;
    }

    /// Считать файлом документа другой: модель взята из архива. Она считается несохранённой.
    pub fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    /// Перейти к состоянию после `steps` первых шагов из [`Document::steps`].
    pub fn go_to(&mut self, steps: usize) -> bool {
        let start = self.revision;
        while self.undo.len() > steps && self.undo() {}
        while self.undo.len() < steps && self.redo() {}
        self.revision != start
    }

    /// Запоминать отменённые шаги, стёртые новой правкой, если их не меньше `steps`.
    pub fn keep_branches(&mut self, steps: usize) {
        self.keep_branches = steps;
    }

    /// Забрать последнюю запомненную ветку.
    pub fn take_branch(&mut self) -> Option<Branch> {
        self.branch.take()
    }

    /// Модель до самого первого из помнимых шагов.
    pub fn first_state(&self) -> Pmx {
        let mut pmx = self.pmx.clone();
        self.undo.iter().rev().for_each(|e| e.saved.put(&mut pmx));
        pmx
    }

    /// Сохранить в прежний файл.
    pub fn save(&mut self) -> Result<(), DocumentSaveError> {
        let path = self.path.clone().ok_or(DocumentSaveError::NoPath)?;
        self.save_as(path)
    }

    /// Сохранить в указанный файл; он становится файлом документа.
    ///
    /// Перед первой в сеансе записью поверх существующего файла рядом
    /// остаётся его копия с добавкой `.bak` к имени.
    pub fn save_as(&mut self, path: impl Into<PathBuf>) -> Result<(), DocumentSaveError> {
        self.save_with(path, &WriteOptions::default())
    }

    /// То же с выбором, как писать. Сама модель остаётся какой была.
    pub fn save_with(&mut self, path: impl Into<PathBuf>, options: &WriteOptions) -> Result<(), DocumentSaveError> {
        let path = path.into();
        if self.backed_up.as_deref() != Some(path.as_path()) && path.is_file() {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(".bak");
            std::fs::copy(&path, path.with_file_name(name)).map_err(DocumentSaveError::Backup)?;
        }
        self.pmx.save_with(&path, options).map_err(DocumentSaveError::Save)?;
        self.backed_up = Some(path.clone());
        self.path = Some(path);
        self.saved_revision = self.revision;
        self.merge = None;
        Ok(())
    }
}
