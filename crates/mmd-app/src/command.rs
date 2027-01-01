//! Команды программы: пункты меню MMD в прежнем порядке, с прежними клавишами, и то, что добавлено.

use eframe::egui::{Key, KeyboardShortcut, Modifiers};

macro_rules! commands {
    ($($name:ident $letter:literal $label:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Command { $($name),* }

        impl Command {
            pub const ALL: &[Command] = &[$(Command::$name),*];

            /// Название по-русски: оно же ключ перевода.
            pub fn key(self) -> &'static str {
                match self { $(Command::$name => $label),* }
            }

            /// Буква из меню MMD.
            pub fn letter(self) -> &'static str {
                match self { $(Command::$name => $letter),* }
            }
        }
    };
}

commands! {
    New "N" "новый проект",
    Open "O" "открыть проект",
    Save "S" "сохранить",
    SaveAs "A" "сохранить как",
    ExportVideo "V" "записать видео",
    ExportPicture "B" "сохранить картинку",
    LoadPose "P" "загрузить позу",
    SavePose "Q" "сохранить позу",
    LoadMotion "M" "загрузить движение",
    SaveMotion "L" "сохранить движение",
    LoadSound "W" "загрузить звук WAV",
    SoundWithFrame "F" "звук при переходе по кадрам",
    SoundOff "D" "без звука",
    SameFolder "E" "открывать прошлую папку",
    Exit "X" "выход",

    NumericInput "O" "ввести числами кость или камеру",
    ZeroAngles "Z" "обнулить углы кости или камеры",
    DeleteUnused "D" "удалить лишние ключи",
    SelectCamera "C" "выбрать все ключи камеры",
    SelectLight "L" "выбрать все ключи света",
    SelectShadow "S" "выбрать все ключи теней",
    SelectGravity "V" "выбрать все ключи притяжения",
    SelectAccessory "A" "выбрать все ключи аксессуаров",
    ScaleCamera "G" "поправить место и углы ключей камеры",
    SelectBones "N" "выбрать все ключи костей",
    SelectMorphs "E" "выбрать все ключи лица",
    SelectShow "M" "выбрать все ключи показа, IK и привязок",
    PasteElsewhere "F" "вставить в другой кадр",
    InsertMain "I" "вставить кадр (кости или камера)",
    DeleteMain "K" "убрать кадр (кости или камера)",
    InsertSecond "U" "вставить кадр (лицо или свет)",
    DeleteSecond "J" "убрать кадр (лицо или свет)",
    ScaleBones "R" "поправить место и углы ключей костей",
    ScaleMorphs "T" "поправить силу ключей лица",
    BiasCenter "B" "сместить ключи центра",

    ScreenSize "O" "размер картинки",
    SeparateWindow "W" "отдельное окно",
    OnTop "F" "отдельное окно поверх всех",
    Tracking "C" "камера и свет следуют движению",
    FollowModel "" "вид следует за моделью",
    FollowBone "" "вид следует за костью",
    Information "D" "сведения на экране",
    Axes "G" "оси и сетка",
    GroundShadow "S" "тень на полу",
    GroundShadowColor "X" "цвет тени на полу",
    GroundShadowClear "T" "прозрачная тень на полу",
    Ghost "V" "полупрозрачные модели",
    HideModels "A" "не показывать модели",
    EdgeWidth "E" "толщина контура",
    EdgeColor "B" "цвет контура",
    Antialias "H" "сглаживание",
    Mipmap "M" "сглаживание текстур вдали",
    SelfShadow "P" "тени на моделях",
    Wireframe "R" "каркас",
    FullScreen "" "на весь экран",
    FpsFree "" "без предела кадров",
    Fps30 "" "не больше 30 кадров в секунду",
    Fps60 "" "не больше 60 кадров в секунду",
    SaveCpu "" "беречь процессор",

    Accessories "A" "правка аксессуаров",
    DrawOrder "O" "порядок рисования моделей",
    CalcOrder "C" "порядок расчёта моделей",
    BlackBackground "D" "чёрный фон",
    LoadBackVideo "L" "загрузить видео на фон",
    LoadBackPicture "R" "загрузить картинку на фон",
    ShowBackVideo "A" "показывать видео на фоне",
    ShowBackPicture "P" "показывать картинку на фоне",
    CaptureOff "V" "снимок экрана для текстур: выключен",
    CaptureScreen "M" "способ 1: весь кадр",
    Capture43 "N" "способ 2: кадр 4:3",
    CaptureVideo "B" "способ 3: видео с фона",

    DeleteLips "" "удалить все ключи рта",
    LipSync "" "движения губ по файлу VSQ",
    ShiftLips "" "сдвинуть ключи рта",
    DeleteEyes "" "удалить все ключи глаз",
    Blink "" "случайные моргания",
    DeleteBrows "" "удалить все ключи бровей",
    ResetMorphs "" "сбросить лицо",
    RegisterMorphs "H" "записать всё лицо",

    PhysicsOnOff "O" "физика по ключам",
    PhysicsAlways "E" "физика всегда",
    PhysicsTrace "T" "физика с переносом в кости",
    PhysicsNever "N" "без физики",
    PhysicsPlay "P" "при проигрывании физика по ключам",
    Bodies "D" "показать тела физики",
    Gravity "G" "притяжение",
    ResetBodies "I" "вернуть тела на места",
    Floor "F" "пол",
    SelectPhysical "B" "выбрать кости с физикой",
    SelectPhysicsKeys "X" "выбрать ключи с физикой",
    ChangePhysicsKeys "C" "сменить физику у ключей",
    AboutPhysics "A" "о расчёте физики",

    Kinect "K" "датчик Kinect",
    CaptureMotion "C" "захват",
    CaptureMirror "R" "лево и право местами",
    CaptureLost "L" "сбрасывать потерянные кости",
    CaptureMan "D" "показывать красного человека",
    CaptureFile "O" "загрузить файл ONI",

    EnglishNames "E" "английские имена",
    ToonTextures "T" "картинки теней (toon)",
    PhysicsModel "B" "физика модели",
    SaveModel "P" "сохранить модель как",
    ReloadTextures "R" "перечитать текстуры",
    DebugArchive "D" "собрать архив для отладки",
    Language "" "сменить язык",
    About "A" "о программе",
    FineShadow "" "чёткие тени",

    EffectMapping "M" "назначение эффектов",
    EffectsOn "E" "эффекты включены",
    EffectsReload "O" "перечитывать изменённые эффекты",
    EffectsSave "S" "сохранять назначения с проектом",
    EffectsRefresh "R" "перечитать все эффекты",
    EffectsLog "L" "журнал эффектов",
    AboutEffects "A" "об эффектах",

    Undo "" "отменить",
    Redo "" "вернуть",
    Play "" "проиграть или остановить",
    CopyKeys "" "копировать ключи",
    PasteKeys "" "вставить ключи",
    PasteReversed "" "вставить ключи зеркально",
    DeleteKeys "" "удалить выбранные ключи",
    CopyPose "" "копировать позу",
    PastePose "" "вставить позу",
    PastePoseReversed "" "вставить позу зеркально",
    Register "" "записать ключ",
    SelectAllBones "" "выбрать все кости",
    SelectChanged "" "выбрать незаписанные кости",
    ResetBones "" "сбросить выбранные кости",
    ToolSelect "" "выбор костей",
    ToolBox "" "выбор костей рамкой",
    ToolRotate "" "вращение кости",
    ToolMove "" "сдвиг кости",
    LocalAxes "" "оси кости или сцены",
    PreviousFrame "" "на кадр назад",
    NextFrame "" "на кадр вперёд",
    PreviousKey "" "к прошлому ключу",
    NextKey "" "к следующему ключу",
    ToMark "" "к кадру-метке",
    FineShadowNote "" "про чёткие тени",
    ShadowMap "" "показать карту теней",
    FirstFrame "" "к первому кадру",
    LastFrame "" "к последнему кадру",
    NextTarget "" "следующая модель",
    PreviousTarget "" "прошлая модель",
    ToStage "" "к камере",
    PreviousBone "" "прошлая кость",
    NextBone "" "следующая кость",
    AutoCurve "" "записывать кривую с панели",
    ViewFront "" "вид спереди",
    ViewBack "" "вид сзади",
    ViewLeft "" "вид слева",
    ViewRight "" "вид справа",
    ViewTop "" "вид сверху",
    ViewBottom "" "вид снизу",
    ViewCamera "" "вид из камеры",
    LoadModel "" "загрузить модель",
    LoadAccessory "" "загрузить аксессуар",
    DeleteModel "" "удалить модель",
    DeleteAccessory "" "удалить аксессуар",
    OutsideParent "" "привязка к чужой кости",
    Stretch "" "растянуть отрезок кадров",
    LegacyView "" "вид как в MMD",
    ModernView "" "новый вид",
    Colors "" "цвета из color.txt",
    Settings "" "настройки",
}

#[derive(Clone, Copy, Debug)]
pub enum Item {
    Do(Command),
    Line,
    /// Подменю.
    Sub(&'static str, &'static str, &'static [Item]),
    /// Список языков.
    Languages,
    /// Недавние проекты.
    Recent,
    /// Только в новом виде: в меню MMD такого нет.
    New(&'static [Item]),
    /// Только в прежнем виде.
    Old(&'static [Item]),
}

pub struct Menu {
    pub key: &'static str,
    pub letter: &'static str,
    pub items: &'static [Item],
}

use Command as C;
use Item::{Do, Languages, Line, Old, Recent, Sub};

/// Черта, которой в новом виде нет.
const OLD_LINE: Item = Old(&[Line]);

pub const MENUS: [Menu; 8] = [
    Menu {
        key: "файл",
        letter: "F",
        items: &[
            Do(C::New),
            Do(C::Open),
            Item::New(&[Recent]),
            Do(C::Save),
            Do(C::SaveAs),
            Line,
            Do(C::ExportVideo),
            Do(C::ExportPicture),
            Line,
            Do(C::LoadPose),
            Do(C::SavePose),
            Line,
            Do(C::LoadMotion),
            Do(C::SaveMotion),
            Line,
            Do(C::LoadSound),
            Do(C::SoundWithFrame),
            Do(C::SoundOff),
            Line,
            Do(C::SameFolder),
            Line,
            Do(C::Exit),
        ],
    },
    Menu {
        key: "правка",
        letter: "D",
        items: &[
            Do(C::NumericInput),
            Do(C::ZeroAngles),
            Line,
            Do(C::DeleteUnused),
            Line,
            Do(C::SelectCamera),
            Do(C::SelectLight),
            Do(C::SelectShadow),
            Do(C::SelectGravity),
            Do(C::SelectAccessory),
            Line,
            Do(C::ScaleCamera),
            Line,
            Do(C::SelectBones),
            Do(C::SelectMorphs),
            Do(C::SelectShow),
            Line,
            Do(C::PasteElsewhere),
            Line,
            Do(C::InsertMain),
            Do(C::DeleteMain),
            Do(C::InsertSecond),
            Do(C::DeleteSecond),
            Line,
            Do(C::ScaleBones),
            Do(C::ScaleMorphs),
            Line,
            Do(C::BiasCenter),
        ],
    },
    Menu {
        key: "вид",
        letter: "V",
        items: &[
            Item::New(&[Do(C::LegacyView), Do(C::ModernView), Line]),
            Do(C::ScreenSize),
            Line,
            Do(C::SeparateWindow),
            Do(C::OnTop),
            Line,
            Do(C::Tracking),
            Line,
            Do(C::Information),
            Do(C::Axes),
            Line,
            Do(C::GroundShadow),
            Do(C::GroundShadowColor),
            Do(C::GroundShadowClear),
            Line,
            Do(C::Ghost),
            Do(C::HideModels),
            Line,
            Do(C::EdgeWidth),
            Do(C::EdgeColor),
            Line,
            Do(C::Antialias),
            OLD_LINE,
            Do(C::Mipmap),
            OLD_LINE,
            Do(C::SelfShadow),
            OLD_LINE,
            Do(C::Wireframe),
            Line,
            Do(C::FullScreen),
            Line,
            Do(C::FpsFree),
            Do(C::Fps30),
            Do(C::Fps60),
            Line,
            Do(C::SaveCpu),
        ],
    },
    Menu {
        key: "фон",
        letter: "B",
        items: &[
            Do(C::Accessories),
            Do(C::DrawOrder),
            Do(C::CalcOrder),
            Line,
            Do(C::BlackBackground),
            Line,
            Do(C::LoadBackVideo),
            Do(C::LoadBackPicture),
            Line,
            Do(C::ShowBackVideo),
            Do(C::ShowBackPicture),
            Line,
            Do(C::CaptureOff),
            Do(C::CaptureScreen),
            Do(C::Capture43),
            Do(C::CaptureVideo),
        ],
    },
    Menu {
        key: "выражение лица",
        letter: "M",
        items: &[
            Do(C::DeleteLips),
            Do(C::LipSync),
            Do(C::ShiftLips),
            Line,
            Do(C::DeleteEyes),
            Do(C::Blink),
            Line,
            Do(C::DeleteBrows),
            Line,
            Do(C::ResetMorphs),
            Line,
            Do(C::RegisterMorphs),
        ],
    },
    Menu {
        key: "расчёт физики",
        letter: "P",
        items: &[
            Do(C::PhysicsOnOff),
            Do(C::PhysicsAlways),
            Do(C::PhysicsTrace),
            Do(C::PhysicsNever),
            Line,
            Do(C::PhysicsPlay),
            Line,
            Do(C::Bodies),
            Line,
            Do(C::Gravity),
            Do(C::ResetBodies),
            Line,
            Do(C::Floor),
            Line,
            Do(C::SelectPhysical),
            Do(C::SelectPhysicsKeys),
            Do(C::ChangePhysicsKeys),
            Line,
            Do(C::AboutPhysics),
        ],
    },
    Menu {
        key: "захват движения",
        letter: "K",
        items: &[
            Do(C::Kinect),
            Line,
            Do(C::CaptureMotion),
            Line,
            Do(C::CaptureMirror),
            Do(C::CaptureLost),
            Do(C::CaptureMan),
            Line,
            Do(C::CaptureFile),
        ],
    },
    Menu {
        key: "справка",
        letter: "H",
        items: &[
            Item::New(&[Sub("язык", "L", &[Languages])]),
            Old(&[Do(C::Language)]),
            Line,
            Sub("доработка модели", "M", &[Do(C::EnglishNames), Do(C::ToonTextures), Do(C::PhysicsModel), Line, Do(C::SaveModel)]),
            Line,
            Do(C::ReloadTextures),
            Line,
            Item::New(&[Do(C::Settings), Line, Do(C::DebugArchive)]),
            Do(C::About),
        ],
    },
];

/// Меню MikuMikuEffect: в MMD оно стоит у правого края.
pub const EFFECTS: Menu = Menu {
    key: "MMEffect",
    letter: "",
    items: &[
        Do(C::EffectMapping),
        Line,
        Do(C::EffectsOn),
        Do(C::EffectsReload),
        Do(C::EffectsSave),
        Line,
        Do(C::EffectsRefresh),
        Do(C::EffectsLog),
        Line,
        Do(C::AboutEffects),
    ],
};

/// Есть ли пункт в меню прежнего вида.
pub fn in_old_menus(command: Command) -> bool {
    fn has(list: &[Item], command: Command) -> bool {
        list.iter().any(|item| match item {
            Do(c) => *c == command,
            Sub(_, _, list) | Old(list) => has(list, command),
            Line | Languages | Recent | Item::New(_) => false,
        })
    }
    MENUS.iter().chain([&EFFECTS]).any(|menu| has(menu.items, command))
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::SHIFT;

/// Клавиши MMD 9.31. Несколько строк на команду — несколько сочетаний.
pub const KEYS: &[(Command, Modifiers, Key)] = &[
    (C::Undo, CTRL, Key::Z),
    // В MMD «вернуть» — Ctrl+X; привычное Ctrl+Y работает тоже.
    (C::Redo, CTRL, Key::X),
    (C::Redo, CTRL, Key::Y),
    (C::Save, CTRL, Key::S),
    (C::Open, CTRL, Key::O),
    (C::New, CTRL, Key::N),
    (C::CopyKeys, CTRL, Key::C),
    (C::PasteKeys, CTRL, Key::V),
    (C::Play, NONE, Key::P),
    (C::Play, NONE, Key::Space),
    (C::PreviousTarget, SHIFT, Key::Tab),
    (C::NextTarget, NONE, Key::Tab),
    (C::SelectAllBones, NONE, Key::A),
    (C::SelectChanged, NONE, Key::S),
    (C::Register, NONE, Key::Enter),
    (C::RegisterMorphs, NONE, Key::H),
    (C::PreviousBone, NONE, Key::ArrowUp),
    (C::NextBone, NONE, Key::ArrowDown),
    (C::ToolMove, NONE, Key::Z),
    (C::ToolRotate, NONE, Key::X),
    (C::ToolSelect, NONE, Key::C),
    (C::ToolBox, NONE, Key::Q),
    (C::LocalAxes, NONE, Key::L),
    (C::ScaleBones, NONE, Key::R),
    (C::BiasCenter, NONE, Key::D),
    (C::BlackBackground, NONE, Key::B),
    (C::HideModels, SHIFT, Key::V),
    (C::Ghost, NONE, Key::V),
    (C::FullScreen, Modifiers::ALT, Key::Enter),
    (C::AutoCurve, NONE, Key::CloseBracket),
    (C::PreviousKey, CTRL, Key::ArrowLeft),
    (C::NextKey, CTRL, Key::ArrowRight),
    (C::PreviousFrame, NONE, Key::ArrowLeft),
    (C::NextFrame, NONE, Key::ArrowRight),
    (C::FirstFrame, NONE, Key::G),
    (C::FirstFrame, NONE, Key::Home),
    (C::LastFrame, NONE, Key::End),
    (C::InsertMain, NONE, Key::I),
    (C::DeleteMain, NONE, Key::K),
    (C::InsertSecond, NONE, Key::U),
    (C::DeleteSecond, NONE, Key::J),
    (C::PasteElsewhere, NONE, Key::F),
    (C::DeleteKeys, NONE, Key::Delete),
    (C::EffectsOn, CTRL.plus(SHIFT), Key::E),
    (C::ViewCamera, NONE, Key::Num0),
    (C::ViewFront, NONE, Key::Num2),
    (C::ViewBack, NONE, Key::Num8),
    (C::ViewRight, NONE, Key::Num4),
    (C::ViewLeft, NONE, Key::Num6),
    (C::ViewTop, NONE, Key::Num5),
    (C::ViewBottom, NONE, Key::Num1),
];

/// Этих сочетаний у MMD нет.
const ONLY_NEW: &[(Modifiers, Key)] = &[
    (CTRL, Key::Y),
    (CTRL, Key::O),
    (CTRL, Key::N),
    (NONE, Key::Space),
    (NONE, Key::Q),
    (NONE, Key::Home),
    (NONE, Key::End),
    (NONE, Key::G),
];

/// А этих нет в новом виде.
const ONLY_OLD: &[(Command, Modifiers, Key)] =
    &[(C::ToMark, NONE, Key::G), (C::FineShadowNote, CTRL, Key::G), (C::ShadowMap, SHIFT, Key::G)];

/// Клавиши вида.
pub fn keys(legacy: bool) -> Vec<(Command, Modifiers, Key)> {
    let ours = |(_, m, k): &(Command, Modifiers, Key)| !legacy || !ONLY_NEW.contains(&(*m, *k));
    KEYS.iter().copied().filter(ours).chain(ONLY_OLD.iter().copied().filter(|_| legacy)).collect()
}

/// Клавиши, которые MMD узнаёт и с зажатыми Ctrl и Shift.
pub fn is_loose(command: Command) -> bool {
    use Command as C;
    matches!(
        command,
        C::InsertMain
            | C::DeleteMain
            | C::InsertSecond
            | C::DeleteSecond
            | C::DeleteKeys
            | C::RegisterMorphs
            | C::PreviousBone
            | C::NextBone
    ) || is_step(command)
}

/// Шаг по кадрам: с Ctrl стрелка идёт уже по ключам.
pub fn is_step(command: Command) -> bool {
    matches!(command, Command::PreviousFrame | Command::NextFrame)
}

/// Вид с какой-нибудь стороны: в MMD его переключает только цифровой блок.
pub fn is_side(command: Command) -> bool {
    matches!(command, C::ViewCamera | C::ViewFront | C::ViewBack | C::ViewLeft | C::ViewRight | C::ViewTop | C::ViewBottom)
}

impl Command {
    /// Клавиша, которую MMD пишет прямо в названии пункта.
    pub fn written_key(self) -> Option<&'static str> {
        Some(match self {
            C::PasteElsewhere => "F",
            C::InsertMain => "I",
            C::DeleteMain => "K",
            C::InsertSecond => "U",
            C::DeleteSecond => "J",
            C::ScaleBones => "R",
            C::Ghost => "V",
            C::RegisterMorphs => "H",
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        sabi_ui::i18n::tr(self.key())
    }

    pub fn shortcut(self) -> Option<KeyboardShortcut> {
        KEYS.iter().find(|(c, ..)| *c == self).map(|(_, modifiers, key)| KeyboardShortcut::new(*modifiers, *key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каждый пункт меню MMD есть ровно один раз, и ни одно сочетание не занято дважды.
    #[test]
    fn menus_and_keys_are_sound() {
        fn walk(items: &[Item], seen: &mut Vec<Command>) {
            for item in items {
                match item {
                    Do(c) => seen.push(*c),
                    Sub(_, _, items) | Item::New(items) => walk(items, seen),
                    _ => {}
                }
            }
        }
        let mut seen = Vec::new();
        MENUS.iter().chain([&EFFECTS]).for_each(|m| walk(m.items, &mut seen));
        for (i, c) in seen.iter().enumerate() {
            assert!(!seen[..i].contains(c), "{c:?} дважды");
        }
        // В меню MMD 9.31 100 пунктов без разделителей; у нас язык — подменю, а не один пункт.
        assert!(seen.len() >= 99, "{}", seen.len());
        for (i, (c, m, k)) in KEYS.iter().enumerate() {
            assert!(!KEYS[..i].iter().any(|(_, om, ok)| om == m && ok == k), "{c:?}: сочетание занято");
        }
    }
}
