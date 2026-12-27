//! Мелочи формата движений.

use mmd_format::vmd::BoneKey;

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
