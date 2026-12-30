# Исходный код

Эта папка для программистов. Чтобы играть, она не нужна: игру скачивают на [главной странице](../README.md).

Игра написана на Rust, движок — Bevy. Код может быть новее готовой игры.

Нужны Rust stable (`x86_64-pc-windows-msvc`) и Visual Studio Build Tools с C++ и Windows SDK.

```
cargo run -p di_game --release
```

- `crates/core` — экономика и правила
- `crates/game` — графика, интерфейс и звук
- `crates/loader` — загрузчик
- `crates/lang` — переводы на другие языки
- `assets` — модели, картинки и звуки, их источники — в [LICENSES.md](assets/LICENSES.md)
- `tools` — вспомогательные скрипты
