# Источники материалов

| Что | Откуда | Лицензия |
|---|---|---|
| `models/` — здания, уличные модели, косметика | Свои: построены скриптами Blender исходной игры (`tools/blender` «Денежной империи») и `tools/blender/styles.py` этого проекта | Собственность проекта |
| `models/citizens.bin` — 500 горожан с анимациями | Свои: [генератор моделей](../tools/citizens/citizens.js) и [движения](../tools/blender/citizen_moves.py) этого проекта; собран из `docs/citizens/citizens-animated.zip` программой `crates/game/examples/pack_citizens.rs` | Собственность проекта |
| `fx/heart.png`, `fx/star.png`, `fx/wave.png` | Свои: нарисованы формулами, `tools/blender/fx.py` исходной игры | Собственность проекта |
| `fonts/FiraSans-Bold.ttf` — надписи города и экран загрузки | Шрифт Fira Sans из поставки Bevy (`bevy_feathers` 0.20.1), © Mozilla Foundation и Telefonica | SIL Open Font License 1.1, текст — `fonts/FiraSans-License.txt` |
| `ui/office.png`, `ui/river.png` — фоны лаунчера и главного меню (`crates/loader/back.jpg` — уменьшенный `river.png`) | Сгенерированы для «Денежной империи» с помощью OpenAI Image Generation (ветка `work/map-and-design`) | [Условия OpenAI](https://openai.com/policies/terms-of-use/) |
| `ui/valley.png` — ночная долина | [Исходный фон «Искромира»](https://github.com/daviduraaa-dev/iskromir/blob/ccd15d3cbe19697be6ce4a6804d254fcfc463d70/assets/valley.png) того же автора | Материал проекта «Искромир» |
| `ui/traveller.png` — путешественник | Модель из [лаунчера «Искромира»](https://github.com/daviduraaa-dev/iskromir/blob/ccd15d3cbe19697be6ce4a6804d254fcfc463d70/src/ui/launcher.rs) адаптирована в [генераторе ракурсов](../tools/launcher/figures.js) | По материалам проекта «Искромир» |
| `ui/entrepreneur.png`, `ui/play.png` — предприниматель и значок запуска | [Генератор лаунчера](../tools/launcher/figures.js) использует [модель горожанина](../tools/citizens/citizens.js) | Собственность проекта |
| `ui/stickers.png` — стикеры окон | Свои: нарисованы в SVG, `tools/stickers/` этого проекта | Собственность проекта |
| `ui/cards/*.png`, `ui/cards/small/*.png` — рисунки товаров и разделов для окон | Свои: нарисованы кодом, генератор [`tools/ui/cards.cjs`](../tools/ui/cards.cjs) (ветка `work/map-and-design`); маленькие карточки вырезает [`tools/ui/thumbs.ps1`](../tools/ui/thumbs.ps1) | Собственность проекта |
| `sounds/click.ogg`, `sounds/cash.ogg`, `sounds/build.ogg`, `sounds/error.ogg` — кнопка, деньги, стройка, отказ | Свои: рассчитаны формулами, [генератор звуков](../tools/sounds/make.mjs) этого проекта | Собственность проекта |
| `sounds/car.ogg`, `sounds/truck.ogg`, `sounds/train.ogg`, `sounds/plane.ogg` — моторы | Свои: тот же генератор | Собственность проекта |
| `sounds/menu.ogg`, `sounds/game-1.ogg`, `sounds/game-2.ogg`, `sounds/game-3.ogg` — музыка меню и игры | Свои: сочинены и сыграны тем же генератором, без чужих мелодий и записей | Собственность проекта |

Из каталога Roblox ничего не взято.
