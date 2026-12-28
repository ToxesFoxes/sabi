# Sabi

**Sabi** (錆, «ржавчина») — редактор моделей MikuMikuDance (PMX 2.0 и 2.1, PMD), написанный на Rust. Замена PMX Editor, который давно не обновляется.

*Sabi (錆, "rust") is a MikuMikuDance model editor (PMX 2.0/2.1, PMD) written in Rust. The interface is available in Russian, English, Japanese and Chinese.*

- Файл, который не правили, сохраняется байт в байт таким же.
- Кости, морфы, веса, физика, материалы, UV, сетка: списками и мышью в 3D-виде.
- Физика на Bullet, позы VPD, движения VMD, эффекты MME.
- Открывает PMX, PMD, X, OBJ, FBX, glTF и VRM; сохраняет PMX, PMD, X и OBJ; обменивается с PMX Editor строками CSV.
- Проверка модели с пояснениями и исправлением.
- Два вида окна: новый и как в PMX Editor. Плагины на Rhai, старые плагины `.dll`.
- История изменений с точками возврата, которые остаются после закрытия программы.

## Скачать

Архив для Windows лежит в [последнем выпуске](https://github.com/ToxesFoxes/sabi/releases/latest). Распакуйте и запустите `sabi.exe`; установка не нужна. О новых версиях программа сообщит сама.

## Собрать

Нужны Rust и Visual Studio Build Tools (C++).

```
cargo run --release -p pmx-app
cargo test --workspace
```

Для команд и сценариев есть `sabi-cli` — отдельный архив в выпуске. Собрать: `cargo run --release -p pmx-cli -- --help`.

## Sabi Dance

В этом же репозитории живёт **Sabi Dance** — замена самого MikuMikuDance на том же движке: сцены, движения, камера, физика, запись видео. Окно бывает двух видов: точь-в-точь как MMD и новое. Проекты `.pmm` общие с MMD. Собрать: `./dist.ps1 -Dance`.

## Лицензия

[GNU GPL версии 3](LICENSE) или новее. Проект не связан с авторами PMX Editor и MikuMikuDance.
