// name: Найти прозрачные материалы
// description: Выбирает материалы, которые в MMD видны насквозь: их ставят в конец списка

let found = [];
for m in range(0, count("materials")) {
    if get("materials", m).diffuse[3] < 0.999 { found.push(m); }
}
select("materials", found);
print(`Прозрачных материалов: ${found.len()}`);
