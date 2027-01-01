//! Мелочи формата движений.

use mmd_format::vmd::{BoneKey, Vmd};

/// Таблица сглаживания из файла, сохранённого MMD 9.31: на месте первых чисел Z и поворота стоит признак физики.
#[test]
fn curves_survive_the_physics_mark() {
    let curves = [[20, 21, 107, 108], [22, 23, 109, 110], [24, 25, 111, 112], [26, 27, 113, 114]];
    for off in [false, true] {
        let key = BoneKey {
            name: "センター".into(),
            frame: 0,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            interpolation: BoneKey::pack(curves, off),
        };
        assert_eq!((key.curves(), key.physics_off()), (curves, off));
    }
    let table = BoneKey::pack([[20, 20, 107, 107]; 4], false);
    assert_eq!(table[..20], [20, 20, 0, 0, 20, 20, 20, 20, 107, 107, 107, 107, 107, 107, 107, 107, 20, 20, 20, 20]);
    assert_eq!(table[28..36], [107, 107, 107, 0, 20, 20, 20, 20]);
}

/// В файле на имя модели 20 байт: длинное имя сверяется по тому, что поместилось.
#[test]
fn a_motion_knows_its_model_by_the_cut_name() {
    let of = |bytes: &[u8]| {
        let mut name = bytes.to_vec();
        name.resize(20, 0);
        Vmd { model_name: name, ..Vmd::default() }
    };
    let sjis = |text: &str| mmd_format::text::encode_sjis(text, 49);
    let long = "あいうえおかきくけこさ";
    assert!(of(&sjis("образец")).is_of("образец"));
    assert!(!of(&sjis("образ")).is_of("образец") && !of(&sjis("образец")).is_of("образ"));
    assert!(!of(b"").is_of("образец"));
    assert!(of(&sjis(long)[..20]).is_of(long) && of(&sjis(long)[..20]).is_of("あいうえおかきくけこ"));
    assert!(!of(&sjis(long)[..18]).is_of(long), "короче места под имя — значит, имя другое");
    // Двадцатый байт приходится на середину знака: мы его бросаем, а MMD пишет половину.
    let odd = "aあいうえおかきくけこさ";
    assert!(of(&sjis(odd)[..19]).is_of(odd) && of(&sjis(odd)[..20]).is_of(odd));
    assert!(!of(&sjis("aあいうえおかきくけ")[..19]).is_of("aあいうえおかきくさ"));
}
