// name: Толщина контура
// description: Умножает толщину контура у выбранных материалов (без выбора — у всех)
// ask: раз = 0.5 "Во сколько раз"

let chosen = selected("materials");
if chosen.is_empty() { for m in range(0, count("materials")) { chosen.push(m); } }
for m in chosen {
    let material = get("materials", m);
    material.edge_size *= раз;
    set("materials", m, material);
}
print(`Материалов: ${chosen.len()}`);
