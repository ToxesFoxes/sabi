// name: Округлить координаты
// description: Округляет положения выбранных вершин до заданного шага: убирает следы чужих программ
// ask: шаг = 0.001 "Шаг сетки"

let moved = 0;
for v in selected("vertices") {
    let p = position(v);
    let q = [];
    for c in p { q.push((c / шаг).round() * шаг); }
    if q != p { moved += 1; }
    set_position(v, q);
}
print(`Сдвинуто вершин: ${moved}`);
