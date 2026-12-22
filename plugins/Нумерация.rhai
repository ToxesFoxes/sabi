// name: Пронумеровать имена
// description: Даёт выбранным костям, материалам или телам имена «основа1», «основа2»…
// ask: список = "bones" "Список: bones, materials, bodies, joints, morphs"
// ask: основа = "имя" "Основа имени"
// ask: первый = 1 "Первый номер"

let number = первый.to_int();
for i in selected(список) {
    let item = get(список, i);
    item.name = `${основа}${number}`;
    set(список, i, item);
    number += 1;
}
print(`Переименовано: ${number - первый.to_int()}`);
