//! Показать, что лежит в проекте MMD.
use mmd_format::pmm::Pmm;

fn main() {
    for path in std::env::args().skip(1) {
        let pmm = match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| Pmm::from_bytes(&b).map_err(|e| e.to_string())) {
            Ok(pmm) => pmm,
            Err(e) => {
                println!("{path}: {e}");
                continue;
            }
        };
        println!("== {path}\n{:?}", pmm.layout);
        for m in &pmm.models {
            println!(
                "модель {} «{}» / {} {} строк {} {:?} parentable {:?} порядок {}/{} вид {} контур {} выбрано {} {:?} последний {}",
                m.index,
                m.name.text(),
                m.name_en.text(),
                m.path.text(),
                m.top_rows,
                m.open_rows,
                m.parentable,
                m.draw_order,
                m.calculate_order,
                m.visible,
                m.edge_width,
                m.selected_bone,
                m.selected_morphs,
                m.last_frame
            );
            println!(
                "  ключей {}+{} {}+{} показ {:?} {:?}",
                m.bone_keys.initial.len(),
                m.bone_keys.more.len(),
                m.morph_keys.initial.len(),
                m.morph_keys.more.len(),
                m.show_keys,
                m.parents_now
            );
        }
        println!("камера {:?}\n  {:?}", pmm.camera_now, pmm.camera_keys);
        println!("свет {:?}\n  {:?}", pmm.light_now, pmm.light_keys);
        println!(
            "аксессуары {} {} {:?}",
            pmm.selected_accessory,
            pmm.accessory_scroll,
            pmm.accessory_names.iter().map(|n| n.text()).collect::<Vec<_>>()
        );
        for a in &pmm.accessories {
            println!(
                "  {} {} {} порядок {} {:?} {:?} сложение {}",
                a.index,
                a.name.text(),
                a.path.text(),
                a.draw_order,
                a.now,
                a.keys,
                a.additive
            );
        }
        println!(
            "{:?}\n{:?}\nтень {} {} {:?}\n{:?}\nдальше {:?}",
            pmm.playback, pmm.gravity_keys, pmm.shadow_on, pmm.shadow_distance, pmm.shadow_keys, pmm.tail, pmm.trailing
        );
    }
}
