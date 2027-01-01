//! Окно на другом языке. Отдельный файл: язык общий на всю программу, и рядом
//! с остальными тестами окна его менять нельзя.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;
use mmd_format::pmx::{Joint, Morph, MorphOffsets, MorphPanel, VertexOffset};
use pmx_app::settings::Settings;
use pmx_app::{App, Launch, i18n};
use pmx_doc::ops::List;
use pmx_doc::primitive::{self, Figure, FigureOptions};

/// Язык один на программу: тесты этого файла идут по очереди.
static TURN: Mutex<()> = Mutex::new(());

fn russian(text: &str) -> bool {
    text.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'))
}

#[test]
fn library_texts_are_recognised() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    i18n::set_language("en");
    let pairs = [
        ("родитель №7 не существует", "parent #7 does not exist"),
        ("Добавлено: вершин 1, граней 2, материалов 3, костей 4 (ещё 5 срослось с имеющимися), морфов 6, тел 7, соединений 8", ""),
        ("модель.pmx: файл обрывается: нужно ещё 4 байт, осталось 1 (раздел «вершины», элемент №3, смещение 0x1F)", ""),
        ("Импорт a.csv: добавлено: 5, граней: 3", "Import a.csv: added: 5, faces: 3"),
        ("убрано повторных записей: 2, битых записей: 1; системных рамок исправлено: 1", ""),
    ];
    for (from, to) in pairs {
        let shown = i18n::dynamic(from);
        if to.is_empty() {
            assert!(!russian(&shown.replace("модель", "")), "{from} → {shown}");
        } else {
            assert_eq!(shown, to);
        }
    }
    i18n::set_language("ja");
    assert_eq!(i18n::tr("Файл"), "ファイル");
    assert!(!russian(i18n::tr("Нормализовать веса")));
    i18n::set_language("zh");
    assert_eq!((i18n::tr("Файл"), i18n::tr("Кости")), ("文件", "骨骼"));
    i18n::set_language("ru");
    assert_eq!((i18n::tr("Файл"), i18n::dynamic("пустое имя").as_str()), ("Файл", "пустое имя"));
}

/// Что в русской сборке PMX Editor осталось по-японски, по-японски звучит у нас слово в слово.
#[test]
fn japanese_follows_the_original() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    i18n::set_language("ja");
    for (ours, original) in [
        ("Добавить выбранное к модели", "追加合成"),
        ("Передвинуть выше", "上へ移動"),
        ("Сменить", "入れ替え"),
        ("Загрузить кости", "ボーン読み込み"),
        ("Убрать прежние анкеры", "既存アンカー初期化"),
        ("Сброс UV", "UV初期化"),
        ("Поменять левые и правые (←→)", "左右(←→)入れ替え"),
        ("Рисование UV", "UV描画"),
        ("Показать контур", "エッジ表示"),
        ("Удалить выбранные материалы?", "選択材質を削除してもよろしいですか？"),
        ("Все кости уже на одном уровне деформации.", "全てのボーンは同一の変形階層になっています."),
        ("Имя не может быть пустым.", "空名は設定できません."),
    ] {
        assert_eq!(i18n::tr(ours), original);
    }
    i18n::set_language("ru");
}

/// Все надписи окна: пройти вкладки и окна программы и собрать, что осталось по-русски.
#[test]
fn the_window_speaks_english() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if pmx_render::Headless::new().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("pmx-app-lang-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (path, settings) = (dir.join("sample.pmx"), dir.join("settings.json"));
    let mut p = pmx_doc::merge::blank();
    p.header.version = 2.1;
    p.info.name = "sample".into();
    let options = FigureOptions { name: "figure".into(), position: [0.0; 3], material: None, bone: true, body: true, soft_body: false };
    primitive::create(&mut p, &Figure::Cube { size: [4.0; 3] }, &options);
    primitive::create(
        &mut p,
        &Figure::Plane { width: 4.0, height: 4.0, columns: 3, rows: 3 },
        &FigureOptions { soft_body: true, ..options },
    );
    p.textures.push("face.png".into());
    p.morphs.push(Morph {
        name: "smile".into(),
        offsets: MorphOffsets::Vertex(vec![VertexOffset { vertex: 0, offset: [1.0; 3] }]),
        name_en: String::new(),
        panel: MorphPanel::Mouth,
    });
    p.joints.push(Joint { name: "joint".into(), ..Joint::default() });
    p.save(&path).unwrap();
    // Первое окно открывается вместе со знакомством, остальные — без него.
    let write = |code: &str, welcomed: bool| {
        Settings { language: code.into(), welcomed, ..Settings::default() }.save(&settings).unwrap();
    };
    write("en", false);

    let mut left = BTreeSet::new();
    let mut open = |tab: &str, commands: &[&str]| {
        let launch = Launch { model: Some(path.clone()), tab: Some(tab.into()), settings: Some(settings.clone()), ..Launch::default() };
        let mut harness = Harness::builder()
            .with_size([1510.0, 890.0])
            .with_context_setup(|ctx| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new())))
            .wgpu_setup(eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().into())
            .build_eframe(|cc| App::new(cc, launch).unwrap());
        while harness.state().is_loading() {
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        for list in [List::Materials, List::Bones, List::Morphs, List::Frames, List::Bodies, List::Joints, List::SoftBodies, List::Textures]
        {
            harness.state_mut().select(list, Some(0));
        }
        harness.run_steps(3);
        for command in commands {
            let ctx = harness.ctx.clone();
            assert!(harness.state_mut().run_command(command, &ctx), "нет команды «{command}»");
            harness.run_steps(3);
            collect(&harness, &format!("{tab}/{command}"), &mut left);
        }
        collect(&harness, tab, &mut left);
        if let Some(shots) = std::env::var_os("PMX_UI_SHOTS").filter(|_| tab == "bones" || tab == "check") {
            harness.render().unwrap().save(Path::new(&shots).join(format!("{}-{tab}.png", Settings::load(&settings).language))).unwrap();
        }
    };
    open("info", &["Теги модели…", "Измерения", "Настройки…"]);
    write("en", true);
    open("vertices", &["Найти команду…"]);
    open("vertices", &["Имена…", "Создать фигуру…", "Консоль сценариев…", "Сочетания клавиш"]);
    for tab in ["materials", "textures", "faces", "bones", "morphs", "frames", "bodies", "joints", "soft", "check"] {
        open(tab, &[]);
    }
    open(
        "bones",
        &[
            "Режим позы",
            "Развёртка UV…",
            "О программе",
            "Эффекты (.fx)…",
            "Отправить в MMD…",
            "Плагины старого редактора…",
            "Тела по выбранным костям…",
            "IK к выбранной кости…",
            "Размер модели…",
        ],
    );
    for code in ["ja", "zh"] {
        write(code, true);
        open("bones", &["Работать с костями"]);
        open("check", &[]);
    }
    i18n::set_language("ru");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(left.is_empty(), "осталось по-русски:\n{}", left.into_iter().collect::<Vec<_>>().join("\n"));
}

fn collect(harness: &Harness<'_, App>, place: &str, left: &mut BTreeSet<String>) {
    // Название языка и файл описания остаются как есть; плагины подписаны своими авторами.
    let allowed = |text: &str| text.contains("Русский") || text.contains("ПРОЧТИ.md");
    let mut queue = vec![harness.root()];
    while let Some(node) = queue.pop() {
        let own = node.accesskit_node();
        for text in [own.label(), own.value()].into_iter().flatten() {
            if russian(&text) && !allowed(&text) {
                left.insert(format!("{place}: {text}"));
            }
        }
        queue.extend(node.children());
    }
}
