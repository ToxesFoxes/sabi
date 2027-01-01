//! Сообщения и вопросы прежнего вида: такие же окошки, как у Windows. Пока окошко
//! открыто, остальная программа ждёт ответа.

use super::form::entry::{ENTRY, Entry, ask_entry};
use super::*;
use sabi_ui::native::{self, Buttons, Sign};

type Agreed = dyn FnOnce(&mut App, &egui::Context);
type Answered = dyn FnOnce(&mut App, bool);

/// Что сделать, когда ответили.
enum Then {
    /// Только после согласия.
    Yes(Box<Agreed>),
    /// После любого ответа.
    Any(Box<Answered>),
}

pub(super) struct Message {
    title: &'static str,
    text: String,
    /// Подпись согласия и отказа; без отказа это просто сообщение.
    yes: &'static str,
    no: Option<&'static str>,
    sign: Sign,
    then: Option<Then>,
    /// Окошко с полем ввода.
    typed: Option<Entry>,
    fresh: bool,
}

/// Долгая работа, которая ждёт, пока появится окошко о ней.
pub(super) struct Busy {
    text: &'static str,
    /// Сколько кадров окошко уже видно.
    frames: u8,
    then: Box<dyn FnOnce(&mut App)>,
}

impl Message {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Заголовок и значок.
    pub fn manner(&self) -> (&'static str, Sign) {
        (self.title, self.sign)
    }

    fn buttons(&self) -> Buttons {
        match self.no {
            None => Buttons::Ok,
            Some(_) if self.yes == "OK" => Buttons::OkCancel,
            Some(_) => Buttons::YesNo,
        }
    }
}

impl App {
    /// Программа ждёт ответа: клавиши и щелчки остальных окон не действуют.
    pub(super) fn waits_answer(&self) -> bool {
        self.sculpt.is_some()
            || self.busy.is_some()
            || self.legacy()
                && (self.classic.archive_open
                    || !self.messages.is_empty()
                    || self.error.is_some()
                    || self.pending.is_some()
                    || self.question.is_some()
                    || self.form.mirror.open
                    || self.names.open
                    || self.dialogs.copy_uv
                    || self.stage.as_ref().is_some_and(|s| s.shown && s.recount.is_some())
                    || self.port.asks()
                    || self.form.readme.waits()
                    || self.form.shaping.waits()
                    || self.plugin_asks()
                    || self.form.frames.picture.open
                    || self.effects.fx.before.is_some()
                    || self.player.as_ref().is_some_and(|p| p.windows.record.is_some())
                    || self.player_app.as_ref().is_some_and(|child| child.waits_answer())
                    || self.second.as_ref().is_some_and(|child| child.waits_answer())
                    || self.transform.as_ref().is_some_and(|child| child.waits_answer()))
    }

    fn post(&mut self, message: Message) {
        self.messages.push_back(message);
    }

    /// Сообщение с одной кнопкой. В новом виде его место — в строке состояния.
    pub(super) fn result(&mut self, text: impl Into<String>) {
        self.tell_as(t!("Результат"), Sign::None, text);
    }

    /// То же с восклицательным знаком: так старый редактор говорил, что ничего не нашлось.
    pub(super) fn remark(&mut self, text: impl Into<String>) {
        self.tell_as(t!("Результат"), Sign::Warning, text);
    }

    pub(super) fn tell_as(&mut self, title: &'static str, sign: Sign, text: impl Into<String>) {
        if !self.legacy() {
            return self.say(text);
        }
        self.post(Message { title, text: text.into(), yes: "OK", no: None, sign, then: None, typed: None, fresh: true });
    }

    /// Об этом надо сказать сразу, но работе оно не мешает: сообщений может быть несколько.
    pub(super) fn alarm(&mut self, text: impl Into<String>) {
        let (title, sign) = (t!("Ошибка"), Sign::Warning);
        self.post(Message { title, text: text.into(), yes: "OK", no: None, sign, then: None, typed: None, fresh: true });
    }

    /// Сообщение с заголовком «Подтверждение»: спрашивать не о чем.
    pub(super) fn nothing_to_ask(&mut self, text: impl Into<String>) {
        self.tell_as(t!("Подтверждение"), Sign::None, text);
    }

    /// То же с восклицательным знаком.
    pub(super) fn caution(&mut self, text: impl Into<String>) {
        self.tell_as(t!("Подтверждение"), Sign::Warning, text);
    }

    /// Сообщение с заголовком «Отчёт».
    pub(super) fn report(&mut self, text: impl Into<String>) {
        let (title, sign) = (t!("Отчёт"), Sign::None);
        self.post(Message { title, text: text.into(), yes: "OK", no: None, sign, then: None, typed: None, fresh: true });
    }

    /// Вопрос «да — нет». Новый вид ни о чём таком не спрашивает: там всё отменяется.
    pub(super) fn confirm(&mut self, text: impl Into<String>, ctx: &egui::Context, then: impl FnOnce(&mut App, &egui::Context) + 'static) {
        if !self.legacy() {
            return then(self, ctx);
        }
        let (yes, no) = (t!("Да"), Some(t!("Нет")));
        self.post(Message {
            title: t!("Подтверждение"),
            text: text.into(),
            yes,
            no,
            sign: Sign::Question,
            then: Some(Then::Yes(Box::new(then))),
            typed: None,
            fresh: true,
        });
    }

    /// Вопрос, на который и «нет» — ответ.
    pub(super) fn choose(&mut self, text: impl Into<String>, then: impl FnOnce(&mut App, bool) + 'static) {
        self.choose_as(t!("Подтверждение"), text, then);
    }

    pub(super) fn choose_as(&mut self, title: &'static str, text: impl Into<String>, then: impl FnOnce(&mut App, bool) + 'static) {
        let (yes, no, sign) = (t!("Да"), Some(t!("Нет")), Sign::Question);
        let then = Some(Then::Any(Box::new(then)));
        self.post(Message { title, text: text.into(), yes, no, sign, then, typed: None, fresh: true });
    }

    /// Предупреждение: `then` выполняется, когда его прочли.
    pub(super) fn warn(&mut self, text: impl Into<String>, then: impl FnOnce(&mut App, &egui::Context) + 'static) {
        self.post(Message {
            title: t!("Предупреждение"),
            text: text.into(),
            yes: "OK",
            no: None,
            sign: Sign::Warning,
            then: Some(Then::Yes(Box::new(then))),
            typed: None,
            fresh: true,
        });
    }

    /// То же, но с кнопками «OK» и «Отмена».
    pub(super) fn agree(&mut self, text: impl Into<String>, then: impl FnOnce(&mut App, &egui::Context) + 'static) {
        let no = Some(t!("Отмена"));
        self.post(Message {
            title: t!("Подтверждение"),
            text: text.into(),
            yes: "OK",
            no,
            sign: Sign::Question,
            then: Some(Then::Yes(Box::new(then))),
            typed: None,
            fresh: true,
        });
    }

    /// Окошко с одним полем.
    pub(super) fn enter(&mut self, title: &'static str, value: String, then: impl FnOnce(&mut App, String) + 'static) {
        self.enter_in(title, ENTRY, value, then);
    }

    /// То же шириной `wide`.
    pub(super) fn enter_in(&mut self, title: &'static str, wide: f32, value: String, then: impl FnOnce(&mut App, String) + 'static) {
        self.type_in(title, Entry { note: String::new(), wide, text: value }, |app, typed| {
            if let Some(typed) = typed {
                then(app, typed);
            }
        });
    }

    /// То же с пояснением над полем; `None` — от ввода отказались.
    pub(super) fn type_in(&mut self, title: &'static str, entry: Entry, then: impl FnOnce(&mut App, Option<String>) + 'static) {
        let then = Then::Any(Box::new(move |app, agreed| {
            let typed = std::mem::take(&mut app.entered_text);
            then(app, agreed.then_some(typed));
        }));
        let no = Some(t!("Отмена"));
        self.post(Message {
            title,
            text: entry.note.clone(),
            yes: "OK",
            no,
            sign: Sign::None,
            then: Some(then),
            typed: Some(entry),
            fresh: true,
        });
    }

    /// Долгая правка: прежний вид сначала показывает окошко «Состояние» с этой надписью.
    pub(super) fn busily(&mut self, text: &'static str, then: impl FnOnce(&mut App) + 'static) {
        if !self.legacy() {
            return then(self);
        }
        self.busy = Some(Busy { text, frames: 0, then: Box::new(then) });
    }

    /// Чем занята программа: надпись окошка «Состояние», если оно на экране.
    pub fn busy_with(&self) -> Option<&str> {
        self.busy.as_ref().map(|b| b.text)
    }

    fn busy_ui(&mut self, ctx: &egui::Context) {
        let Some(mut busy) = self.busy.take() else { return };
        ctx.set_cursor_icon(egui::CursorIcon::Wait);
        super::form::status(ctx, busy.text, 155.0);
        ctx.request_repaint();
        // Отдельному окну Windows нужен лишний кадр, чтобы появиться.
        busy.frames += 1;
        if busy.frames > 2 {
            return (busy.then)(self);
        }
        self.busy = Some(busy);
    }

    pub(super) fn messages_ui(&mut self, ctx: &egui::Context) {
        self.busy_ui(ctx);
        // Ошибка в прежнем виде — тоже окошко: строки состояния у PMX Editor не было.
        if self.legacy()
            && self.screenshot.is_none()
            && let Some(error) = &self.error
        {
            let text = crate::i18n::dynamic(error).to_owned();
            if native::ask(t!("Ошибка"), &text, Buttons::Ok, Sign::Warning).is_some() {
                self.error = None;
                return;
            }
            if show(ctx, t!("Ошибка"), &text, "OK", None).is_some() {
                self.error = None;
            }
            return;
        }
        let Some(message) = self.messages.front_mut() else { return };
        let fresh = std::mem::take(&mut message.fresh);
        let shown = match &mut message.typed {
            Some(entry) => ask_entry(ctx, message.title, entry, fresh),
            None => native::ask(message.title, &message.text, message.buttons(), message.sign)
                .or_else(|| show(ctx, message.title, &message.text, message.yes, message.no)),
        };
        let Some(answer) = shown else { return };
        let Some(message) = self.messages.pop_front() else { return };
        self.entered_text = message.typed.map(|entry| entry.text).unwrap_or_default();
        match message.then {
            Some(Then::Yes(then)) if answer => then(self, ctx),
            Some(Then::Any(then)) => then(self, answer),
            _ => {}
        }
        if self.busy.is_some() {
            ctx.request_repaint();
        }
    }
}

/// Нарисовать окошко. Возвращает ответ, когда его дали.
fn show(ctx: &egui::Context, title: &str, text: &str, yes: &str, no: Option<&str>) -> Option<bool> {
    let mut answer = None;
    let mut body = |ui: &mut egui::Ui| {
        ui.set_max_width(420.0);
        ui.add_space(6.0);
        if !text.is_empty() {
            ui.label(text);
        }
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button = |text: &str| egui::Button::new(text).min_size(egui::vec2(75.0, 23.0));
            if let Some(no) = no
                && ui.add(button(no)).clicked()
            {
                answer = Some(false);
            }
            if ui.add(button(yes)).clicked() {
                answer = Some(true);
            }
        });
        // Enter и Escape приходят в то окно, где стоит вопрос.
        let (enter, escape) = ui.ctx().input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if answer.is_none() && (enter || escape) {
            answer = Some(enter || no.is_none());
        }
    };
    if crate::pane::is_apart(ctx) {
        let mut open = true;
        let window = crate::pane::Window::new(title).id(sabi_ui::classic::own(ctx, ("сообщение", title))).open(&mut open).resizable(false);
        window.default_width(400.0).show(ctx, body);
        if !open {
            answer = answer.or(Some(no.is_none()));
        }
    } else {
        egui::Modal::new(sabi_ui::classic::own(ctx, ("сообщение", title))).backdrop_color(egui::Color32::TRANSPARENT).show(ctx, |ui| {
            ui.strong(title);
            ui.separator();
            body(ui);
        });
    }
    answer
}
