// name: Сводка о модели
// description: Печатает размеры модели и самые тяжёлые материалы

let i = info();
print(`Модель: ${i.name}`);
for l in ["vertices", "materials", "bones", "morphs", "bodies", "joints"] {
    print(`${l}: ${count(l)}`);
}
let heavy = [];
for m in range(0, count("materials")) {
    let material = get("materials", m);
    heavy.push([material.index_count / 3, material.name]);
}
heavy.sort(|a, b| if a[0] > b[0] { -1 } else if a[0] < b[0] { 1 } else { 0 });
for m in heavy.extract(0, 5) {
    print(`${m[0]} граней — ${m[1]}`);
}
for problem in check() {
    print(problem);
}
