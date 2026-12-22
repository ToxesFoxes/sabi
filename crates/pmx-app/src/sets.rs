//! Именованные наборы выбранного: вершины и строки списков. Хранятся в
//! отдельном файле JSON — в самой модели для них места нет.

use pmx_doc::ops::List;
use serde::{Deserialize, Serialize};

use crate::app::OpenModel;
use crate::vertices::SelectMode;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectionSet {
    pub name: String,
    pub vertices: Vec<usize>,
    pub materials: Vec<usize>,
    pub bones: Vec<usize>,
    pub morphs: Vec<usize>,
    pub bodies: Vec<usize>,
    pub joints: Vec<usize>,
}

impl SelectionSet {
    /// Всё, что сейчас выбрано в модели.
    pub(crate) fn take(model: &OpenModel, name: String) -> Self {
        let of = |list| model.selection.get(list).all();
        Self {
            name,
            vertices: model.selected_vertices(),
            materials: of(List::Materials),
            bones: of(List::Bones),
            morphs: of(List::Morphs),
            bodies: of(List::Bodies),
            joints: of(List::Joints),
        }
    }

    fn lists(&self) -> [(List, &[usize]); 5] {
        [
            (List::Materials, &self.materials),
            (List::Bones, &self.bones),
            (List::Morphs, &self.morphs),
            (List::Bodies, &self.bodies),
            (List::Joints, &self.joints),
        ]
    }

    pub fn count(&self) -> usize {
        self.vertices.len() + self.lists().iter().map(|(_, own)| own.len()).sum::<usize>()
    }

    /// Выбрать набор. Номера, которых в модели уже нет, пропускаются.
    pub(crate) fn apply(&self, model: &mut OpenModel, mode: SelectMode) {
        model.remember_selection();
        model.select_vertices(self.vertices.iter().copied(), mode);
        for (list, own) in self.lists() {
            let len = list.len(model.doc.pmx());
            let own = own.iter().copied().filter(|i| *i < len);
            let picked = model.selection.of(list);
            match mode {
                SelectMode::Replace => picked.set_many(own, None),
                SelectMode::Add => picked.add(own),
                SelectMode::Remove => {
                    let gone: Vec<usize> = own.collect();
                    picked.set_many(picked.all().into_iter().filter(|i| !gone.contains(i)), picked.primary());
                }
            }
        }
    }
}
