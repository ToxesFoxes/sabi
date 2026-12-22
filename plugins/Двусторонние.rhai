// name: Двусторонние грани
// description: Включает или выключает рисование обеих сторон у выбранных материалов (без выбора — у всех)
// ask: включить = true "Рисовать обе стороны"

let chosen = selected("materials");
if chosen.is_empty() { for m in range(0, count("materials")) { chosen.push(m); } }
for m in chosen {
    let material = get("materials", m);
    // Бит 1 — «рисовать обе стороны».
    let on = material.flags % 2 == 1;
    if on != включить { material.flags += if включить { 1 } else { -1 }; }
    set("materials", m, material);
}
print(`Материалов: ${chosen.len()}`);
