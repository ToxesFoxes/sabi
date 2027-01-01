//! Отмена и повтор в режиме позы и последняя поза, к которой можно вернуться.
//!
//! Поза в модель не пишется, поэтому истории документа о ней неизвестно. Здесь
//! запоминается каждое законченное изменение: протащили манипулятор, поправили
//! число, сдвинули ползунок морфа, отразили или сбросили позу. Правки самой
//! модели, сделанные в режиме позы, отменяются в общем порядке с ней.

use super::*;

/// Больше шагов позы не хранится: старые забываются.
const STEPS: usize = 512;
/// Название шага, который разом меняет и модель, и позу.
pub(super) const BAKE: &str = "Записать позу в модель";
/// Под этим именем шаг позы виден в меню.
const NAME: &str = "поза";

/// Поза и ползунки морфов вместе с ней.
#[derive(Clone, Default, PartialEq)]
struct PoseState {
    hand: hand::Hand,
    weights: Vec<f32>,
}

struct Step {
    /// Другая сторона шага: для отмены — поза до него, для повтора — после.
    state: PoseState,
    /// Сколько шагов было в истории модели сразу после этого шага.
    model_steps: usize,
    /// Шаг записал позу в модель: модель отменяется вместе с позой.
    baked: bool,
}

/// История позы одной открытой модели. Выход из режима позы её не стирает.
#[derive(Default)]
pub(super) struct PoseHistory {
    now: PoseState,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Правки модели до входа в режим позы: их отсюда не отменить.
    base: usize,
    /// Поза, с которой вышли из режима.
    last: Option<PoseState>,
}

impl Step {
    /// Сколько шагов должно быть в истории модели, чтобы повтор дошёл до этого.
    fn redone_from(&self) -> usize {
        self.model_steps.saturating_sub(usize::from(self.baked))
    }
}

impl PoseHistory {
    fn push(&mut self, next: PoseState, model_steps: usize, baked: bool) {
        let state = std::mem::replace(&mut self.now, next);
        self.undo.push(Step { state, model_steps, baked });
        self.redo.clear();
        if self.undo.len() > STEPS {
            self.undo.remove(0);
        }
    }
}

impl App {
    fn shown_pose(&self) -> Option<(&hand::Hand, &[f32])> {
        let playback = self.playback.as_ref().filter(|p| p.manual)?;
        Some((&playback.hand, &self.model.as_ref()?.morph_weights))
    }

    /// Поза изменилась с последнего запомненного шага.
    fn pose_pending(&self) -> bool {
        let now = &self.pose_history.now;
        self.shown_pose().is_some_and(|(hand, weights)| {
            // Другое число морфов — это правка модели, а не позы.
            *hand != now.hand || (weights.len() == now.weights.len() && *weights != now.weights[..])
        })
    }

    /// Запомнить нынешнюю позу шагом истории, если она изменилась.
    pub(super) fn keep_pose(&mut self) -> bool {
        let Some((hand, weights)) = self.shown_pose() else { return false };
        let steps = self.document().map_or(0, Document::undo_steps);
        if !self.pose_pending() {
            if weights.len() != self.pose_history.now.weights.len() {
                self.pose_history.now.weights = weights.to_vec();
            }
            return false;
        }
        let next = PoseState { hand: hand.clone(), weights: weights.to_vec() };
        self.pose_history.push(next, steps, false);
        true
    }

    /// То же каждый кадр. Пока мышь тащит или число набирают, шаг ещё не закончен.
    pub(super) fn track_pose(&mut self, ctx: &egui::Context) {
        if !self.is_posing() || ctx.input(|i| i.pointer.any_down()) || ctx.text_edit_focused() {
            return;
        }
        if self.keep_pose() {
            // Кнопка «Отменить» должна ожить сразу.
            ctx.request_repaint();
        }
    }

    /// Подготовить историю к входу в режим позы. Прежняя поза остаётся в ней шагом раньше.
    pub(super) fn begin_pose(&mut self) {
        let Some(model) = &self.model else { return };
        if self.is_posing() {
            return;
        }
        // Ползунки могли сдвинуть и вне режима позы: это не её шаг.
        self.pose_history.now.weights.clone_from(&model.morph_weights);
        self.pose_history.now.hand.fit(model.doc.pmx());
        if self.pose_history.undo.is_empty() {
            self.pose_history.base = model.doc.undo_steps();
        }
    }

    /// Режим позы сейчас закончится: запомнить позу, чтобы к ней можно было вернуться.
    pub(super) fn end_pose(&mut self) {
        if !self.is_posing() {
            return;
        }
        self.keep_pose();
        if !self.pose_history.now.hand.is_still() {
            self.pose_history.last = Some(self.pose_history.now.clone());
        }
    }

    /// Поза записана в модель и начата заново: один шаг на двоих.
    pub(super) fn pose_baked(&mut self) {
        let Some((hand, weights)) = self.shown_pose() else { return };
        let next = PoseState { hand: hand.clone(), weights: weights.to_vec() };
        let steps = self.document().map_or(0, Document::undo_steps);
        self.pose_history.push(next, steps, true);
        // Прежняя поза отсчитывалась от прежней модели.
        self.pose_history.last = None;
    }

    fn put_pose(&mut self, state: &PoseState) {
        let (Some(playback), Some(model)) = (self.playback.as_mut().filter(|p| p.manual), &mut self.model) else { return };
        playback.put_back(state.hand.clone());
        playback.hand.fit(model.doc.pmx());
        playback.hand.forget_grown();
        if model.morph_weights.len() == state.weights.len() {
            model.morph_weights.clone_from(&state.weights);
        }
        // Тела возвращаются на места: иначе они рванулись бы за костями.
        playback.shown = None;
        playback.physics = None;
        self.pose_grab = None;
    }

    /// Есть ли поза, с которой вышли из режима и которую можно вернуть.
    pub fn has_last_pose(&self) -> bool {
        let last = self.pose_history.last.as_ref();
        last.is_some_and(|last| self.shown_pose().is_none_or(|(hand, _)| *hand != last.hand))
    }

    /// Вернуть позу, с которой в прошлый раз вышли из режима. Режим включается сам.
    pub fn restore_last_pose(&mut self) {
        if !self.has_last_pose() {
            return;
        }
        self.enter_pose();
        self.keep_pose();
        if let Some(last) = self.pose_history.last.take() {
            self.put_pose(&last);
            self.keep_pose();
        }
    }

    /// Модель правили позже, чем позу: первой отменяется она.
    fn model_is_newer(&self) -> bool {
        let history = &self.pose_history;
        let last = history.undo.last().map_or(history.base, |step| step.model_steps);
        !self.pose_pending() && self.document().is_some_and(|d| d.undo_steps() > last)
    }

    /// Что отменит «Отменить».
    pub fn undo_name(&self) -> Option<&str> {
        if !self.is_posing() || self.model_is_newer() {
            return self.document()?.undo_label();
        }
        let baked = self.pose_history.undo.last().is_some_and(|step| step.baked);
        (self.pose_pending() || !self.pose_history.undo.is_empty()).then_some(if baked && !self.pose_pending() { BAKE } else { NAME })
    }

    /// Что вернёт «Повторить».
    pub fn redo_name(&self) -> Option<&str> {
        let document = self.document()?;
        if !self.is_posing() {
            return document.redo_label();
        }
        if self.pose_pending() {
            return None;
        }
        match self.pose_history.redo.last() {
            Some(step) if document.undo_steps() >= step.redone_from() || document.redo_label().is_none() => {
                Some(if step.baked { BAKE } else { NAME })
            }
            _ => document.redo_label(),
        }
    }

    /// Сколько шагов можно отменить.
    pub(super) fn undo_count(&self) -> usize {
        let steps = self.document().map_or(0, Document::undo_steps);
        let history = &self.pose_history;
        if self.is_posing() { history.undo.len() + steps.saturating_sub(history.base) } else { steps }
    }

    pub fn undo(&mut self) {
        self.keep_pose();
        if !self.is_posing() || self.model_is_newer() {
            return self.undo_here();
        }
        let Some(mut step) = self.pose_history.undo.pop() else { return };
        // Запись позы могли уже отменить вне режима: тогда модель не трогается.
        if step.baked && self.document().is_some_and(|d| d.undo_steps() == step.model_steps && d.undo_label() == Some(BAKE)) {
            self.undo_model();
        }
        std::mem::swap(&mut step.state, &mut self.pose_history.now);
        let state = self.pose_history.now.clone();
        self.pose_history.redo.push(step);
        self.put_pose(&state);
    }

    pub fn redo(&mut self) {
        self.keep_pose();
        if !self.is_posing() {
            return self.redo_here();
        }
        let steps = self.document().map_or(0, Document::undo_steps);
        let next = self.document().and_then(Document::redo_label).map(str::to_owned);
        let ours = self.pose_history.redo.last().is_some_and(|step| steps >= step.redone_from() || next.is_none());
        if !ours {
            return self.redo_here();
        }
        let Some(mut step) = self.pose_history.redo.pop() else { return };
        if step.baked && steps + 1 == step.model_steps && next.as_deref() == Some(BAKE) {
            self.redo_model();
        }
        std::mem::swap(&mut step.state, &mut self.pose_history.now);
        let state = self.pose_history.now.clone();
        self.pose_history.undo.push(step);
        self.put_pose(&state);
    }
}
