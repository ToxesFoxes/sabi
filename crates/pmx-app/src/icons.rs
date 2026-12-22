//! Значки панели инструментов. Рисуются линиями, а не берутся из шрифта:
//! в системных шрифтах нужных знаков может не быть.

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    New,
    Open,
    Save,
    Undo,
    Redo,
    Knife,
    Cube,
    Unwrap,
    Pose,
    Quad,
    Flat,
    Frame,
    Add,
    Copy,
    Delete,
    Up,
    Down,
    Point,
    Select,
    Lasso,
    Brush,
    Triangle,
    Ring,
    Off,
    Move,
    Rotate,
    Scale,
    Gizmo,
    Vertex,
    Bone,
    Body,
    Joint,
    Wire,
    Normals,
    Hide,
    Show,
    Isolate,
    Mirror,
    Weight,
    Text,
    Texture,
    Build,
    Params,
    Sets,
    Clean,
    Check,
    Light,
    Merge,
    Keys,
    Search,
    Play,
    Tree,
}

/// Значок команды по её названию; `None` — у команды только подпись.
pub fn of(title: &str) -> Option<Icon> {
    Some(match title {
        "Создать" => Icon::New,
        "Открыть…" => Icon::Open,
        "Сохранить" => Icon::Save,
        "Отменить" => Icon::Undo,
        "Повторить" => Icon::Redo,
        "Нож" => Icon::Knife,
        "Создать фигуру…" => Icon::Cube,
        "Развёртка UV…" => Icon::Unwrap,
        "Режим позы" => Icon::Pose,
        "Четыре вида" => Icon::Quad,
        "Без перспективы" => Icon::Flat,
        "Показать модель целиком" => Icon::Frame,
        "Копировать строки" => Icon::Copy,
        "Удалить выбранное" => Icon::Delete,
        "Выбор щелчком" => Icon::Point,
        "Выбор рамкой" => Icon::Select,
        "Выбор обводкой" => Icon::Lasso,
        "Выбор кистью" => Icon::Brush,
        "Выбор по граням" => Icon::Triangle,
        "Выбор кругом" => Icon::Ring,
        "Мышь не выбирает" => Icon::Off,
        "Манипулятор: двигать" => Icon::Move,
        "Манипулятор: вращать" => Icon::Rotate,
        "Манипулятор: растягивать" => Icon::Scale,
        "Показывать манипулятор" => Icon::Gizmo,
        "Работать с вершинами" => Icon::Vertex,
        "Показывать вершины" => Icon::Vertex,
        "Работать с гранями" => Icon::Triangle,
        "Работать с костями" => Icon::Bone,
        "Показывать кости" => Icon::Bone,
        "Работать с телами" => Icon::Body,
        "Показывать тела" => Icon::Body,
        "Работать с соединениями" => Icon::Joint,
        "Показывать соединения" => Icon::Joint,
        "Показывать рёбра" => Icon::Wire,
        "Показывать нормали" => Icon::Normals,
        "Скрыть выбранное" => Icon::Hide,
        "Показать всё скрытое" => Icon::Show,
        "Показать только выбранное" => Icon::Isolate,
        "Маскировка…" => Icon::Hide,
        "Зеркальная пара" => Icon::Mirror,
        "Отзеркалить сетку" => Icon::Mirror,
        "Отразить позу" => Icon::Mirror,
        "Кисть весов" => Icon::Weight,
        "Показывать веса цветом" => Icon::Weight,
        "Объёмный текст…" => Icon::Text,
        "Просмотр текстуры…" => Icon::Texture,
        "Построение щелчками…" => Icon::Build,
        "Параметры объекта…" => Icon::Move,
        "Параметры выбора…" => Icon::Params,
        "Наборы выбора…" => Icon::Sets,
        "Авточистка" => Icon::Clean,
        "Проверка модели" => Icon::Check,
        "Исправить все замечания" => Icon::Check,
        "Параметры отображения…" => Icon::Light,
        "Показывать свою тень" => Icon::Light,
        "Слить близкие вершины…" => Icon::Merge,
        "Собрать в одну вершину" => Icon::Merge,
        "Добавить модель…" => Icon::Merge,
        "Сочетания клавиш" => Icon::Keys,
        "Настройка интерфейса…" => Icon::Params,
        "Настройки…" => Icon::Params,
        "Найти команду…" => Icon::Search,
        "Открыть движение VMD…" => Icon::Play,
        "Показать выбранное" => Icon::Search,
        _ => return None,
    })
}

/// Нарисовать значок поверх готовой кнопки.
pub fn on_button(ui: &egui::Ui, response: &egui::Response, icon: Icon, enabled: bool) {
    let color = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color().gamma_multiply(0.45) };
    let side = (response.rect.height() - 9.0).clamp(12.0, 18.0);
    paint(ui.painter(), Rect::from_center_size(response.rect.center(), vec2(side, side)), icon, color);
}

/// Маленькая кнопка-значок с подсказкой; подсказка же служит названием для программ чтения с экрана.
pub fn small_button(ui: &mut egui::Ui, enabled: bool, icon: Icon, name: &str) -> egui::Response {
    named_button(ui, enabled, false, icon, name, name)
}

/// То же с отдельным названием и подсказкой; `on` — кнопка нажата.
pub fn named_button(ui: &mut egui::Ui, enabled: bool, on: bool, icon: Icon, name: &str, hint: &str) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new("").selected(on).min_size(vec2(28.0, 24.0)));
    on_button(ui, &response, icon, enabled);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    response.on_hover_text(hint).on_disabled_hover_text(hint)
}

/// Нарисовать значок в квадрате `rect`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    // Рисунок задан на поле 16×16.
    let side = rect.width().min(rect.height());
    let origin = rect.center() - vec2(side, side) * 0.5;
    let at = |(x, y): (f32, f32)| -> Pos2 { origin + vec2(x, y) * (side / 16.0) };
    let line = |points: &[(f32, f32)]| {
        painter.line(points.iter().map(|p| at(*p)).collect(), stroke);
    };
    let ring = |points: &[(f32, f32)]| {
        let closed: Vec<(f32, f32)> = points.iter().chain(points.first()).copied().collect();
        painter.line(closed.iter().map(|p| at(*p)).collect(), stroke);
    };
    let circle = |centre, radius: f32| {
        painter.circle_stroke(at(centre), radius * side / 16.0, stroke);
    };
    // Дуга окружности от угла до угла, в четвертях оборота.
    let arc = |centre: (f32, f32), radius: f32, from: f32, to: f32| {
        let points: Vec<(f32, f32)> = (0..=12)
            .map(|k| (from + (to - from) * k as f32 / 12.0) * std::f32::consts::FRAC_PI_2)
            .map(|a| (centre.0 + radius * a.cos(), centre.1 + radius * a.sin()))
            .collect();
        painter.line(points.iter().map(|p| at(*p)).collect(), stroke);
    };
    let dot = |centre, radius: f32| {
        painter.circle_filled(at(centre), radius * side / 16.0, color);
    };
    match icon {
        Icon::New => {
            ring(&[(3.0, 2.0), (9.5, 2.0), (13.0, 5.5), (13.0, 14.0), (3.0, 14.0)]);
            line(&[(9.5, 2.0), (9.5, 5.5), (13.0, 5.5)]);
        }
        Icon::Open => {
            line(&[(2.0, 13.0), (2.0, 3.5), (6.0, 3.5), (7.5, 5.5), (13.0, 5.5), (13.0, 7.5)]);
            ring(&[(2.0, 13.0), (4.5, 7.5), (15.0, 7.5), (12.5, 13.0)]);
        }
        Icon::Save => {
            ring(&[(2.0, 2.0), (11.5, 2.0), (14.0, 4.5), (14.0, 14.0), (2.0, 14.0)]);
            line(&[(5.0, 2.0), (5.0, 6.0), (10.5, 6.0), (10.5, 2.0)]);
            line(&[(4.5, 14.0), (4.5, 9.0), (11.5, 9.0), (11.5, 14.0)]);
        }
        Icon::Undo => {
            line(&[(6.0, 2.5), (2.5, 6.0), (6.0, 9.5)]);
            line(&[(2.5, 6.0), (9.5, 6.0)]);
            arc((9.5, 9.75), 3.75, -1.0, 1.0);
            line(&[(9.5, 13.5), (6.0, 13.5)]);
        }
        Icon::Redo => {
            line(&[(10.0, 2.5), (13.5, 6.0), (10.0, 9.5)]);
            line(&[(13.5, 6.0), (6.5, 6.0)]);
            arc((6.5, 9.75), 3.75, 3.0, 1.0);
            line(&[(6.5, 13.5), (10.0, 13.5)]);
        }
        Icon::Knife => {
            ring(&[(2.0, 9.5), (12.0, 1.5), (14.0, 3.0), (6.0, 11.0)]);
            line(&[(4.0, 11.0), (2.0, 14.0)]);
        }
        Icon::Cube => {
            ring(&[(8.0, 1.5), (14.0, 4.75), (14.0, 11.25), (8.0, 14.5), (2.0, 11.25), (2.0, 4.75)]);
            line(&[(2.0, 4.75), (8.0, 8.0), (14.0, 4.75)]);
            line(&[(8.0, 8.0), (8.0, 14.5)]);
        }
        Icon::Unwrap => {
            ring(&[(2.0, 2.0), (14.0, 2.0), (14.0, 14.0), (2.0, 14.0)]);
            line(&[(2.0, 6.0), (14.0, 6.0)]);
            line(&[(2.0, 10.0), (14.0, 10.0)]);
            line(&[(6.0, 2.0), (6.0, 14.0)]);
            line(&[(10.0, 2.0), (10.0, 14.0)]);
        }
        Icon::Pose => {
            circle((9.5, 2.8), 1.7);
            line(&[(8.5, 5.0), (7.5, 9.5), (11.0, 11.5), (11.0, 15.0)]);
            line(&[(7.5, 9.5), (6.0, 12.5), (2.5, 13.5)]);
            line(&[(3.0, 7.5), (8.3, 6.0), (12.5, 8.5)]);
        }
        Icon::Quad => {
            ring(&[(2.0, 2.0), (14.0, 2.0), (14.0, 14.0), (2.0, 14.0)]);
            line(&[(8.0, 2.0), (8.0, 14.0)]);
            line(&[(2.0, 8.0), (14.0, 8.0)]);
        }
        Icon::Flat => {
            ring(&[(2.0, 5.5), (10.5, 5.5), (10.5, 14.0), (2.0, 14.0)]);
            line(&[(2.0, 5.5), (5.5, 2.0), (14.0, 2.0), (14.0, 10.5), (10.5, 14.0)]);
            line(&[(10.5, 5.5), (14.0, 2.0)]);
        }
        Icon::Frame => {
            line(&[(2.0, 5.5), (2.0, 2.0), (5.5, 2.0)]);
            line(&[(10.5, 2.0), (14.0, 2.0), (14.0, 5.5)]);
            line(&[(14.0, 10.5), (14.0, 14.0), (10.5, 14.0)]);
            line(&[(5.5, 14.0), (2.0, 14.0), (2.0, 10.5)]);
            dot((8.0, 8.0), 2.0);
        }
        Icon::Add => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Copy => {
            ring(&[(2.0, 5.0), (10.0, 5.0), (10.0, 14.0), (2.0, 14.0)]);
            line(&[(6.0, 5.0), (6.0, 2.0), (14.0, 2.0), (14.0, 11.0), (10.0, 11.0)]);
        }
        Icon::Delete => {
            line(&[(3.5, 3.5), (12.5, 12.5)]);
            line(&[(12.5, 3.5), (3.5, 12.5)]);
        }
        Icon::Up => {
            line(&[(8.0, 13.5), (8.0, 3.0)]);
            line(&[(4.0, 7.0), (8.0, 3.0), (12.0, 7.0)]);
        }
        Icon::Down => {
            line(&[(8.0, 2.5), (8.0, 13.0)]);
            line(&[(4.0, 9.0), (8.0, 13.0), (12.0, 9.0)]);
        }
        Icon::Point => {
            dot((8.0, 8.0), 2.4);
        }
        Icon::Select => {
            for k in 0..4 {
                let t = 2.5 + k as f32 * 3.2;
                line(&[(t, 2.5), (t + 1.6, 2.5)]);
                line(&[(t, 13.5), (t + 1.6, 13.5)]);
                line(&[(2.5, t), (2.5, t + 1.6)]);
                line(&[(13.5, t), (13.5, t + 1.6)]);
            }
        }
        Icon::Lasso => {
            ring(&[(3.0, 6.0), (6.0, 2.5), (11.5, 3.0), (14.0, 7.0), (10.5, 10.5), (5.5, 9.5)]);
            line(&[(5.5, 9.5), (6.5, 12.0), (4.0, 14.0)]);
        }
        Icon::Brush => {
            circle((8.0, 8.0), 5.5);
            dot((8.0, 8.0), 1.6);
        }
        Icon::Triangle => {
            ring(&[(8.0, 2.5), (14.0, 13.0), (2.0, 13.0)]);
        }
        Icon::Ring => {
            circle((8.0, 8.0), 5.0);
            line(&[(8.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Off => {
            circle((8.0, 8.0), 5.5);
            line(&[(4.1, 4.1), (11.9, 11.9)]);
        }
        Icon::Move => {
            line(&[(8.0, 1.5), (8.0, 14.5)]);
            line(&[(1.5, 8.0), (14.5, 8.0)]);
            line(&[(6.0, 3.5), (8.0, 1.5), (10.0, 3.5)]);
            line(&[(6.0, 12.5), (8.0, 14.5), (10.0, 12.5)]);
            line(&[(3.5, 6.0), (1.5, 8.0), (3.5, 10.0)]);
            line(&[(12.5, 6.0), (14.5, 8.0), (12.5, 10.0)]);
        }
        Icon::Rotate => {
            arc((8.0, 8.0), 5.5, -0.6, 2.6);
            line(&[(9.0, 1.5), (12.0, 3.8), (9.0, 6.0)]);
        }
        Icon::Scale => {
            ring(&[(2.0, 8.5), (7.5, 8.5), (7.5, 14.0), (2.0, 14.0)]);
            line(&[(8.5, 7.5), (14.0, 2.0)]);
            line(&[(9.5, 2.0), (14.0, 2.0), (14.0, 6.5)]);
        }
        Icon::Gizmo => {
            line(&[(4.0, 12.0), (4.0, 2.0)]);
            line(&[(4.0, 12.0), (14.0, 12.0)]);
            line(&[(4.0, 12.0), (10.0, 6.0)]);
            dot((4.0, 12.0), 1.8);
        }
        Icon::Vertex => {
            ring(&[(3.0, 3.0), (13.0, 3.0), (13.0, 13.0), (3.0, 13.0)]);
            for p in [(3.0, 3.0), (13.0, 3.0), (13.0, 13.0), (3.0, 13.0)] {
                dot(p, 1.8);
            }
        }
        Icon::Bone => {
            circle((4.0, 12.0), 2.0);
            ring(&[(5.0, 9.5), (13.5, 2.5), (6.5, 11.0)]);
        }
        Icon::Body => {
            circle((8.0, 8.0), 5.5);
            line(&[(2.5, 8.0), (13.5, 8.0)]);
            line(&[(8.0, 2.5), (8.0, 13.5)]);
        }
        Icon::Tree => {
            line(&[(3.0, 2.5), (3.0, 12.5), (7.0, 12.5)]);
            line(&[(3.0, 7.0), (7.0, 7.0)]);
            line(&[(3.0, 2.5), (13.0, 2.5)]);
            line(&[(9.5, 7.0), (13.5, 7.0)]);
            line(&[(9.5, 12.5), (13.5, 12.5)]);
        }
        Icon::Joint => {
            circle((4.5, 8.0), 2.8);
            circle((11.5, 8.0), 2.8);
        }
        Icon::Wire => {
            ring(&[(8.0, 2.0), (14.0, 13.0), (2.0, 13.0)]);
            ring(&[(5.0, 7.5), (11.0, 7.5), (8.0, 13.0)]);
        }
        Icon::Normals => {
            line(&[(2.0, 12.0), (8.0, 9.5), (14.0, 12.0)]);
            line(&[(2.5, 11.5), (1.5, 5.0)]);
            line(&[(8.0, 9.5), (8.0, 2.5)]);
            line(&[(13.5, 11.5), (14.5, 5.0)]);
        }
        Icon::Hide => {
            ring(&[(1.5, 8.0), (5.0, 4.5), (11.0, 4.5), (14.5, 8.0), (11.0, 11.5), (5.0, 11.5)]);
            line(&[(3.0, 13.5), (13.0, 2.5)]);
        }
        Icon::Show => {
            ring(&[(1.5, 8.0), (5.0, 4.5), (11.0, 4.5), (14.5, 8.0), (11.0, 11.5), (5.0, 11.5)]);
            circle((8.0, 8.0), 2.0);
        }
        Icon::Isolate => {
            ring(&[(1.5, 8.0), (5.0, 4.5), (11.0, 4.5), (14.5, 8.0), (11.0, 11.5), (5.0, 11.5)]);
            dot((8.0, 8.0), 2.4);
        }
        Icon::Mirror => {
            line(&[(8.0, 1.5), (8.0, 14.5)]);
            ring(&[(6.0, 4.0), (6.0, 12.0), (1.5, 12.0)]);
            ring(&[(10.0, 4.0), (10.0, 12.0), (14.5, 12.0)]);
        }
        Icon::Weight => {
            line(&[(14.0, 2.0), (7.5, 8.5)]);
            ring(&[(7.0, 8.0), (8.5, 9.5), (6.0, 13.0), (2.0, 14.0), (3.5, 10.0)]);
        }
        Icon::Text => {
            line(&[(3.0, 13.5), (8.0, 2.5), (13.0, 13.5)]);
            line(&[(5.0, 9.5), (11.0, 9.5)]);
        }
        Icon::Texture => {
            ring(&[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0)]);
            line(&[(2.0, 11.5), (6.0, 7.0), (9.0, 10.0), (11.0, 8.5), (14.0, 11.5)]);
            dot((10.5, 5.7), 1.2);
        }
        Icon::Build => {
            ring(&[(2.5, 12.5), (6.0, 3.5), (11.0, 11.0)]);
            line(&[(12.0, 1.5), (12.0, 6.5)]);
            line(&[(9.5, 4.0), (14.5, 4.0)]);
        }
        Icon::Params => {
            line(&[(2.0, 4.0), (14.0, 4.0)]);
            line(&[(2.0, 8.0), (14.0, 8.0)]);
            line(&[(2.0, 12.0), (14.0, 12.0)]);
            dot((5.0, 4.0), 1.8);
            dot((11.0, 8.0), 1.8);
            dot((7.0, 12.0), 1.8);
        }
        Icon::Sets => {
            ring(&[(3.0, 2.0), (13.0, 2.0), (13.0, 14.0), (8.0, 10.5), (3.0, 14.0)]);
        }
        Icon::Clean => {
            line(&[(12.5, 2.0), (8.5, 7.5)]);
            ring(&[(6.0, 6.5), (10.5, 9.0), (8.5, 14.0), (2.0, 12.0)]);
        }
        Icon::Check => {
            line(&[(2.5, 8.5), (6.5, 12.5), (13.5, 3.5)]);
        }
        Icon::Light => {
            circle((8.0, 8.0), 2.8);
            line(&[(8.0, 1.0), (8.0, 3.5)]);
            line(&[(8.0, 12.5), (8.0, 15.0)]);
            line(&[(1.0, 8.0), (3.5, 8.0)]);
            line(&[(12.5, 8.0), (15.0, 8.0)]);
        }
        Icon::Merge => {
            line(&[(2.0, 3.0), (7.0, 8.0), (2.0, 13.0)]);
            line(&[(7.0, 8.0), (14.0, 8.0)]);
            dot((7.0, 8.0), 1.8);
        }
        Icon::Keys => {
            ring(&[(1.5, 4.0), (14.5, 4.0), (14.5, 12.5), (1.5, 12.5)]);
            line(&[(4.0, 7.0), (5.0, 7.0)]);
            line(&[(7.5, 7.0), (8.5, 7.0)]);
            line(&[(11.0, 7.0), (12.0, 7.0)]);
            line(&[(4.5, 10.0), (11.5, 10.0)]);
        }
        Icon::Search => {
            circle((6.5, 6.5), 4.2);
            line(&[(9.8, 9.8), (14.0, 14.0)]);
        }
        Icon::Play => {
            ring(&[(4.0, 2.5), (13.0, 8.0), (4.0, 13.5)]);
        }
    }
}
