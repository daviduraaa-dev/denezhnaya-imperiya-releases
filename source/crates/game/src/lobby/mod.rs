//! Лаунчер и меню используют одни настройки экрана, разные исполняемые файлы.
//! До выбора ячейки экономика не запускается и сохранения не меняются.
mod company;
mod erase;
mod friends;
mod screen;
mod slots;
mod updates;
use company::Next;
use screen::launcher;

use bevy::{
    asset::io::file::FileAssetReader,
    prelude::*,
    window::{PrimaryWindow, WindowMode},
};
use di_core::{
    Country,
    logo::Logo,
    net,
    save::Slot,
    settings::{MUSIC, SFX},
    setup::{self, Frequency, Lineup, Mode, Setup},
};
use di_lang::{Key, Lang, Phrase, phrase, tr};
use serde::{Deserialize, Serialize};
use slots::Catalog;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

mod finish;
pub use company::{Identity, Picking, pick, picked};
pub use finish::{Feedback, button_finish};
pub use friends::{Friends, Profile, local_only};
pub use screen::HELP;
pub use updates::repaired;

pub fn assets_folder() -> PathBuf {
    let base = FileAssetReader::get_base_path();
    base.ancestors()
        .map(|p| p.join("assets"))
        .find(|p| p.join("models/catalog.json").is_file())
        .unwrap_or_else(|| base.join("assets"))
}

pub fn executable() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(format!(
        "denezhnaya-imperiya{}",
        std::env::consts::EXE_SUFFIX
    )))
}

/// Проверка без человека: пишет партии во временную папку, а не в партии игрока.
fn is_check(arg: &str) -> bool {
    let checks = ["--demo-", "--bench", "--film", "--fly"];
    checks.iter().any(|check| arg.starts_with(check))
}

/// Папка партий: `--saves папка`; проверки ([`is_check`]) не трогают партии игрока.
/// Готовая игра (`tools/package.ps1`) держит партии рядом с собой, откуда бы её ни запустили.
pub fn saves_folder() -> PathBuf {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--saves")
        && let Some(folder) = args.get(i + 1)
    {
        return folder.into();
    }
    if args.iter().any(|a| is_check(a)) {
        return std::env::temp_dir().join(format!("di-demo-{}", std::process::id()));
    }
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent()
        .and_then(packaged_saves)
        .unwrap_or_else(|| "saves".into())
}

/// Готовая игра — та, у которой `assets` лежит рядом с exe. Файл `saves.txt` называет другую папку
/// партий: так игра продолжает партии, начатые через `play.cmd`.
fn packaged_saves(folder: &Path) -> Option<PathBuf> {
    if !folder.join("assets/models/catalog.json").is_file() {
        return None;
    }
    let other = fs::read_to_string(folder.join("saves.txt")).unwrap_or_default();
    let other = other.trim_start_matches('\u{feff}').trim();
    Some(folder.join(if other.is_empty() { "saves" } else { other }))
}

fn prefs_path() -> PathBuf {
    saves_folder().join("display.json")
}

const SIZES: [(u32, u32); 4] = [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440)];

/// Качество графики города: уровень подробности моделей, тени, сглаживание.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    #[default]
    High,
    Medium,
    Low,
    Minimal,
}

impl Quality {
    fn next(self) -> Self {
        match self {
            Self::High => Self::Medium,
            Self::Medium => Self::Low,
            Self::Low => Self::Minimal,
            Self::Minimal => Self::High,
        }
    }

    /// Название и чем уровень отличается.
    pub fn text(self) -> (Key, Key) {
        match self {
            Self::High => (
                Key("Высокое"),
                Key("Детальные модели, отражения и сглаживание ×4"),
            ),
            Self::Medium => (Key("Среднее"), Key("Меньше деталей вдали, без сглаживания")),
            Self::Low => (
                Key("Низкое"),
                Key("Упрощённые здания и материалы, без теней"),
            ),
            Self::Minimal => (
                Key("Минимальное"),
                Key("Самые простые модели, без уличных деталей и теней"),
            ),
        }
    }

    /// Подробные модели и тени.
    pub fn detailed(self) -> bool {
        matches!(self, Self::High | Self::Medium)
    }
}

/// Пункт настроек: одни и те же в меню и во время партии.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pref {
    Language,
    Fullscreen,
    Resolution,
    Vsync,
    Quality,
    Shadows,
    Sound,
    Music,
    Effects,
    Sensitivity,
    /// Только в лаунчере: сама игра себя не обновляет.
    AutoUpdate,
}

#[derive(Resource, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Preferences {
    /// В настройках до версии с переводами его нет: такой игрок остаётся на русском.
    pub language: Lang,
    size: usize,
    pub fullscreen: bool,
    pub quality: Quality,
    pub shadows: bool,
    pub vsync: bool,
    /// Звук включён; громкости остаются прежними.
    pub sound: bool,
    /// Громкость музыки и остальных звуков, проценты.
    music: u8,
    effects: u8,
    /// Чувствительность мыши и колеса на карте и у персонажа, проценты.
    sensitivity: u16,
    /// Лаунчер ставит новую версию без вопросов.
    auto_update: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Lang::Ru,
            size: 0,
            fullscreen: false,
            quality: Quality::High,
            shadows: true,
            vsync: true,
            sound: true,
            music: (MUSIC.default * 100.0) as u8,
            effects: (SFX.default * 100.0) as u8,
            sensitivity: 100,
            auto_update: false,
        }
    }
}

impl Preferences {
    pub fn read() -> Self {
        let mut p: Self = match fs::read(prefs_path()) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            // проверки без человека ищут русские надписи
            Err(_) if std::env::args().any(|a| is_check(&a)) => Self::default(),
            Err(_) => Self {
                language: di_loader::sys::system_language(),
                ..Self::default()
            },
        };
        p.size %= SIZES.len();
        p.music = p.music.min(100);
        p.effects = p.effects.min(100);
        let (slow, fast) = (PACES[0], PACES[PACES.len() - 1]);
        p.sensitivity = p.sensitivity.clamp(slow, fast);
        // `--quality high|medium|low|minimal` — для замеров, в настройки не записывается
        let args: Vec<String> = std::env::args().collect();
        if let Some(q) = args
            .windows(2)
            .find(|w| w[0] == "--quality")
            .map(|w| w[1].clone())
            && let Ok(q) = serde_json::from_value(serde_json::Value::String(q))
        {
            p.quality = q;
        }
        // `--lang en|fr|pt-BR|es|ru|long` — язык на один запуск
        let lang = args.windows(2).find(|w| w[0] == "--lang");
        if let Some(lang) = lang.and_then(|w| Lang::from_code(&w[1])) {
            p.language = lang;
        }
        p
    }

    /// Множитель движений мыши и колеса.
    pub fn sensitivity(self) -> f32 {
        f32::from(self.sensitivity) / 100.0
    }

    /// Громкость музыки от 0 до 1.
    pub fn music_level(self) -> f32 {
        self.level(self.music)
    }

    /// Громкость остальных звуков от 0 до 1.
    pub fn sound_level(self) -> f32 {
        self.level(self.effects)
    }

    fn level(self, percent: u8) -> f32 {
        f32::from(if self.sound { percent } else { 0 }) / 100.0
    }

    pub fn size(self) -> (u32, u32) {
        SIZES[self.size % SIZES.len()]
    }

    pub fn mode(self) -> WindowMode {
        if self.fullscreen {
            WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary)
        } else {
            WindowMode::Windowed
        }
    }

    /// Режим и размер окна.
    pub fn show(self, window: &mut Window) {
        window.mode = self.mode();
        let (w, h) = self.size();
        window.resolution =
            bevy::window::WindowResolution::new(w, h).with_scale_factor_override(1.);
    }

    /// Следующее значение пункта, `step` — вперёд или назад.
    pub fn turn(&mut self, pref: Pref, step: i32) {
        match pref {
            Pref::Language => {
                let now = Lang::ALL.iter().position(|&l| l == self.language);
                self.language = Lang::ALL[cycle(now.unwrap_or(0), Lang::ALL.len(), step)];
            }
            Pref::Fullscreen => self.fullscreen ^= true,
            Pref::Resolution => self.size = cycle(self.size, SIZES.len(), step),
            Pref::Vsync => self.vsync ^= true,
            Pref::Quality => self.quality = self.quality.next(),
            Pref::Shadows => self.shadows ^= true,
            Pref::Sound => self.sound ^= true,
            Pref::Music => self.music = louder(self.music, step),
            Pref::Effects => self.effects = louder(self.effects, step),
            Pref::Sensitivity => {
                let now = PACES.iter().position(|&p| p >= self.sensitivity);
                self.sensitivity = PACES[cycle(now.unwrap_or(3), PACES.len(), step)];
            }
            Pref::AutoUpdate => self.auto_update ^= true,
        }
    }

    /// Пункты, которые сейчас на что-то влияют, с подписями.
    pub fn rows(self) -> Vec<(Pref, String)> {
        let yes = |v| if v { tr!("Вкл.") } else { tr!("Выкл.") };
        let (w, h) = self.size();
        let window = if self.fullscreen {
            tr!("Во весь экран")
        } else {
            tr!("Оконный режим")
        };
        let quality = self.quality.text().0;
        let language = tr!("Язык     {language}", language = self.language.name());
        let mut rows = vec![(Pref::Language, language), (Pref::Fullscreen, window)];
        if !self.fullscreen {
            rows.push((Pref::Resolution, tr!("Окно     {w} × {h}", w, h)));
        }
        rows.push((
            Pref::Vsync,
            tr!(
                "Вертикальная синхронизация    {vsync}",
                vsync = yes(self.vsync)
            ),
        ));
        rows.push((
            Pref::Quality,
            tr!("Качество графики     {quality}", quality),
        ));
        if self.quality.detailed() {
            rows.push((
                Pref::Shadows,
                tr!("Тени     {shadows}", shadows = yes(self.shadows)),
            ));
        }
        rows.push((
            Pref::Sound,
            tr!("Звук     {sound}", sound = yes(self.sound)),
        ));
        if self.sound {
            rows.push((Pref::Music, tr!("Музыка  {music} %", music = self.music)));
            rows.push((
                Pref::Effects,
                tr!("Звуки  {effects} %", effects = self.effects),
            ));
        }
        rows.push((
            Pref::Sensitivity,
            tr!(
                "Чувствительность мыши     {sensitivity} %",
                sensitivity = self.sensitivity
            ),
        ));
        rows
    }

    pub fn save(self) -> io::Result<()> {
        let dest = prefs_path();
        fs::create_dir_all(saves_folder())?;
        let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(
            &tmp,
            serde_json::to_vec_pretty(&self).map_err(io::Error::other)?,
        )?;
        fs::rename(tmp, dest)
    }
}

#[derive(Resource)]
pub struct Play {
    pub slot: Slot,
    pub new_game: bool,
    /// Настройки новой партии; при продолжении не используются.
    pub setup: Setup,
    pub friends: Friends,
    /// Название и логотип новой компании; `None` — партия продолжается.
    pub company: Option<Identity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Settings,
    News,
    /// «Как играть».
    Help,
    Load,
    /// «Удалить партию?»
    Erase,
    /// Название и логотип.
    Company,
    /// Новая партия: «По умолчанию» или «Свои настройки».
    Setup,
    Custom,
    /// Игра по сети.
    Friends,
    Join,
}

/// Игра, выбранная в лаунчере.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Title {
    Empire,
    Iskromir,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Choose(Title),
    /// Повернуть фигуру в лаунчере.
    Turn(i8),
    Page(Page),
    Run,
    New,
    Select(Slot),
    /// Спросить, удалить ли партию.
    AskErase(Slot),
    Erase,
    /// Название и логотип для чужой партии.
    Company,
    /// Название набрано, логотип выбран.
    Named,
    /// Готовый значок и его цвет.
    Icon(u8),
    Tint(u8),
    /// Свой логотип из файла.
    Upload,
    /// Следующая страница списка партий.
    Sheet,
    Pref(Pref),
    /// Следующий язык прямо из главного меню: выбор сразу записан.
    Language,
    Apply,
    Exit,
    Default,
    Custom,
    Start,
    Strong,
    Cash,
    BotCash,
    Good,
    Bad,
    /// Строка ввода.
    Type(friends::Field),
    /// Открыть партию для друзей.
    Host(Slot),
    HostNew,
    /// Партия из найденных в сети.
    Found(usize),
    Join,
    /// Скачать и поставить новую версию игры.
    Update,
    StopUpdate,
    CheckUpdate,
}

impl Action {
    /// Клетки выбора: стрелки вверх и вниз проходят их ряды целиком, влево и вправо — по одной.
    fn group(self) -> Option<u8> {
        match self {
            Self::Icon(_) => Some(0),
            Self::Tint(_) => Some(1),
            _ => None,
        }
    }

    /// Значение меняется стрелками влево и вправо.
    fn adjustable(self) -> bool {
        matches!(
            self,
            Self::Strong
                | Self::Cash
                | Self::BotCash
                | Self::Good
                | Self::Bad
                | Self::Language
                | Self::Pref(Pref::Language)
                | Self::Pref(Pref::Music | Pref::Effects | Pref::Sensitivity)
        )
    }
}

/// Варианты начального капитала в своих настройках.
const CASH: [f64; 7] = [
    100_000.0,
    250_000.0,
    500_000.0,
    1_000_000.0,
    2_500_000.0,
    5_000_000.0,
    setup::MAX_CASH,
];

/// Следующий вариант по кругу, `step` — вперёд или назад.
fn cycle(i: usize, count: usize, step: i32) -> usize {
    (i as i32 + step).rem_euclid(count as i32) as usize
}

/// Ступени чувствительности: пределы те же, что в исходных настройках (0,3–3).
const PACES: [u16; 10] = [30, 50, 80, 100, 120, 150, 180, 200, 250, 300];

/// Громкость меняется по 10 %, после 100 — снова 0.
fn louder(percent: u8, step: i32) -> u8 {
    cycle(usize::from(percent / 10), 11, step) as u8 * 10
}

/// Язык надписей на экране. Меняется — всё показанное пора написать заново.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct Spoken(pub Lang);

/// Подключить переводы и включить язык игрока: до первого окна.
pub fn speak(prefs: Preferences) {
    di_lang::load_all();
    di_lang::select(prefs.language);
}

/// В окне настроек язык виден сразу, до «Применить»; отмена возвращает прежний.
fn follow_language(
    prefs: Res<Preferences>,
    lobby: Option<ResMut<Lobby>>,
    mut spoken: ResMut<Spoken>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    let lang = lobby.as_ref().map_or(prefs.language, |l| l.draft.language);
    if spoken.0 == lang {
        return;
    }
    di_lang::select(lang);
    spoken.0 = lang;
    if let Some(mut lobby) = lobby {
        lobby.dirty = true;
        window.title = if lobby.launcher.is_some() {
            launcher_title()
        } else {
            tr!("Денежная империя")
        };
    }
}

pub fn launcher_title() -> String {
    tr!("Денежная империя  ·  Искромир")
}

/// В меню нажата кнопка: мышью или с клавиатуры.
#[derive(Message)]
pub struct Chosen;

#[derive(Resource)]
pub struct Lobby {
    /// Выбранная игра; `None` — главное меню самой игры.
    launcher: Option<Title>,
    /// Ракурс фигуры в лаунчере.
    rotation: f32,
    page: Page,
    draft: Preferences,
    catalog: Option<Catalog>,
    message: Option<Phrase>,
    selected: usize,
    dirty: bool,
    root: Option<Entity>,
    /// Страница списка партий.
    sheet: usize,
    /// Настройки новой партии.
    setup: Setup,
    /// Капитал ботов такой же, как у игрока.
    same_cash: bool,
    network: friends::Network,
    company: company::Draft,
    erase: Option<erase::Erase>,
    /// Список партий пора прочитать.
    rescan: bool,
    /// Обновление игры; есть только в лаунчере.
    updates: Option<updates::Updates>,
}

impl Lobby {
    pub fn menu(prefs: Preferences) -> Self {
        Self {
            launcher: None,
            rotation: 0.,
            page: Page::Home,
            draft: prefs,
            catalog: None,
            message: None,
            selected: 0,
            dirty: true,
            root: None,
            sheet: 0,
            setup: Setup::default(),
            same_cash: true,
            network: friends::Network::read(),
            company: company::Draft::read(),
            erase: None,
            rescan: true,
            updates: None,
        }
    }

    pub fn error(&mut self, reason: Phrase) {
        self.message = Some(reason);
        self.dirty = true;
    }

    /// Настройки, которые сейчас выбирают; вне окна настроек они равны сохранённым.
    pub fn draft(&self) -> Preferences {
        self.draft
    }

    /// Меню ещё не перерисовано после последнего действия.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn needs_catalog(&self) -> bool {
        self.launcher.is_none() && self.catalog.is_none()
    }

    /// Список партий пора прочитать; отвечает так один раз.
    pub fn due_scan(&mut self) -> bool {
        self.launcher.is_none() && std::mem::take(&mut self.rescan)
    }

    fn can_run(&self) -> bool {
        self.launcher == Some(Title::Empire) && self.page == Page::Home
    }

    /// Есть хотя бы одна исправная партия: в меню первой стоит «Продолжить».
    pub fn has_games(&self) -> bool {
        self.catalog.as_ref().is_some_and(|c| c.latest().is_some())
    }

    /// Партии не помещаются на одну страницу списка.
    pub fn has_more(&self) -> bool {
        self.catalog.as_ref().is_some_and(|c| c.sheets() > 1)
    }

    /// Куда ведут Esc и «Назад».
    fn before(&self) -> Page {
        match self.page {
            Page::Custom => Page::Setup,
            Page::Setup => Page::Company,
            Page::Join => Page::Friends,
            Page::Erase => Page::Load,
            Page::Company => match self.company.next {
                Next::Setup => Page::Home,
                Next::Host => Page::Friends,
                Next::Join => Page::Join,
            },
            _ => Page::Home,
        }
    }

    fn go(&mut self, page: Page) {
        if page == Page::Join {
            // от этого зависит название по умолчанию
            self.company.next = Next::Join;
        }
        self.page = page;
        self.selected = 0;
        self.message = None;
        self.dirty = true;
    }
}

pub enum LobbyPlugin {
    Launcher,
    Game,
    Direct,
}

impl Plugin for LobbyPlugin {
    fn build(&self, app: &mut App) {
        let prefs = Preferences::read();
        app.add_plugins(crate::icon::IconPlugin)
            .insert_resource(prefs)
            .insert_resource(Spoken(prefs.language))
            .init_resource::<crate::logo::LogoImages>()
            .add_message::<Chosen>()
            .add_message::<bevy::input::keyboard::KeyboardInput>()
            .add_systems(PreUpdate, fit_ui)
            .add_systems(PostUpdate, finish::animate)
            // в том же кадре, что и щелчок: меню рисуется уже на новом языке
            .add_systems(
                Update,
                follow_language.after(interact).before(screen::render),
            )
            .add_systems(
                Update,
                (
                    slots::receive,
                    company::receive,
                    erase::receive,
                    friends::search,
                    friends::typing,
                    interact,
                    screen::render,
                )
                    .chain()
                    .run_if(resource_exists::<Lobby>),
            );
        if !matches!(self, Self::Direct) {
            let mut lobby = Lobby::menu(prefs);
            if matches!(self, Self::Launcher) {
                lobby.launcher = Some(Title::Empire);
                lobby.updates = Some(updates::start());
                app.add_systems(Startup, launcher::load).add_systems(
                    Update,
                    (
                        updates::follow.before(interact),
                        (
                            launcher::panorama,
                            launcher::rotate,
                            launcher::highlight,
                            updates::progress,
                        )
                            .after(screen::render),
                    ),
                );
            }
            app.insert_resource(lobby);
        }
    }
}

fn fit_ui(window: Single<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let factor = (window.width() / 1280.)
        .min(window.height() / 720.)
        .max(0.25);
    if (scale.0 - factor).abs() > 0.001 {
        scale.0 = factor;
    }
}

/// Чтение заголовков и проверка данных вынесены из кадра.
pub fn scan(commands: Commands, country: Arc<Country>) {
    slots::scan(commands, country);
}

/// Закрыть меню и запустить партию.
fn play(
    commands: &mut Commands,
    lobby: &mut Lobby,
    slot: Slot,
    new: Option<(Setup, Identity)>,
    friends: Friends,
) {
    let (setup, company) = new.unzip();
    commands.insert_resource(Play {
        slot,
        new_game: setup.is_some(),
        setup: setup.unwrap_or_default(),
        friends,
        company,
    });
    commands.remove_resource::<Lobby>();
    screen::remove(commands, lobby);
}

fn game_path() -> io::Result<PathBuf> {
    let path = executable()?;
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            tr!("Нет файла игры рядом с лаунчером. Соберите оба приложения."),
        ));
    }
    if !assets_folder().join("models/catalog.json").is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            tr!("Не найдена папка assets с моделями"),
        ));
    }
    Ok(path)
}

fn launch() -> io::Result<()> {
    // После успешного запуска лаунчер закрывается, игра живёт отдельно.
    let _game = Command::new(game_path()?).spawn()?;
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn interact(
    mut commands: Commands,
    mut lobby: ResMut<Lobby>,
    mut prefs: ResMut<Preferences>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut buttons: Query<(
        &screen::Button,
        &ComputedNode,
        &bevy::ui::UiGlobalTransform,
        &mut Feedback,
    )>,
    mut exit: MessageWriter<AppExit>,
    mut pressed: MessageWriter<Chosen>,
) {
    if lobby.dirty {
        return;
    }
    let count = buttons.iter().count();
    if count == 0 {
        return;
    }
    let groups: Vec<_> = buttons
        .iter()
        .filter_map(|b| Some((b.0.index, b.0.action.group()?)))
        .collect();
    let group = |index| groups.iter().find(|g| g.0 == index).map(|g| g.1);
    let row = group(lobby.selected);
    let mut walk = |step| {
        loop {
            lobby.selected = (lobby.selected + step) % count;
            if row.is_none() || group(lobby.selected) != row {
                break;
            }
        }
    };
    if keys.just_pressed(KeyCode::ArrowUp) {
        walk(count - 1);
    } else if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::Tab) {
        walk(1);
    }
    let (mut chosen, mut clicked) = (None, lobby.selected);
    for (button, node, tr, mut feedback) in &mut buttons {
        let hover = window
            .physical_cursor_position()
            .is_some_and(|p| node.contains_point(*tr, p));
        let selected = button.index == lobby.selected;
        feedback.set_if_neq(Feedback::new(
            hover,
            selected,
            mouse.pressed(MouseButton::Left),
        ));
        if (hover && mouse.just_pressed(MouseButton::Left))
            || (selected && keys.just_pressed(KeyCode::Enter))
        {
            chosen = Some(button.action);
            clicked = button.index;
        }
    }
    let mut step = 1;
    let (left, right) = (
        keys.just_pressed(KeyCode::ArrowLeft),
        keys.just_pressed(KeyCode::ArrowRight),
    );
    if row.is_some() && (left || right) {
        let next = lobby.selected + if left { count - 1 } else { 1 };
        if group(next % count) == row {
            lobby.selected = next % count;
        }
    } else if chosen.is_none() && (left || right) {
        let selected = buttons
            .iter()
            .map(|b| b.0)
            .find(|b| b.index == lobby.selected);
        if let Some(button) = selected.filter(|b| b.action.adjustable()) {
            chosen = Some(button.action);
            step = if left { -1 } else { 1 };
        }
    }
    if keys.just_pressed(KeyCode::Escape) && lobby.page != Page::Home {
        chosen = Some(Action::Page(lobby.before()));
    }
    if lobby.launcher.is_some() {
        if keys.just_pressed(KeyCode::Digit1) {
            chosen = Some(Action::Choose(Title::Empire));
        } else if keys.just_pressed(KeyCode::Digit2) {
            chosen = Some(Action::Choose(Title::Iskromir));
        } else if lobby.page == Page::Home && (left || right) {
            chosen = Some(Action::Turn(if left { -1 } else { 1 }));
        }
    }
    let Some(action) = chosen else { return };
    pressed.write(Chosen);
    if !matches!(action, Action::Turn(_)) {
        lobby.dirty = true;
        lobby.message = None;
    }
    match action {
        Action::Choose(title) => {
            lobby.launcher = Some(title);
            lobby.rotation = 0.;
            lobby.draft = *prefs;
            lobby.go(Page::Home);
        }
        Action::Turn(step) => lobby.rotation += f32::from(step) * 2.,
        Action::Page(page) => {
            lobby.draft = *prefs;
            lobby.go(page);
        }
        Action::Run if !lobby.can_run() => {}
        // Загрузка обновления игре не мешает: остановится и потом продолжится с того же места.
        Action::Run if lobby.updates.as_mut().is_some_and(|u| !u.stop()) => {
            lobby.message = Some(phrase!("Ставим новую версию, подождите несколько секунд."));
        }
        Action::Run => match launch() {
            Ok(()) => {
                exit.write(AppExit::Success);
            }
            Err(e) => lobby.message = Some(e.into()),
        },
        Action::New => {
            lobby.setup = Setup::default();
            lobby.same_cash = true;
            lobby.company.next = Next::Setup;
            lobby.go(Page::Company);
        }
        Action::Company => {
            lobby.go(Page::Company);
        }
        Action::HostNew => {
            lobby.company.next = Next::Host;
            lobby.go(Page::Company);
        }
        Action::Icon(icon) => {
            let color = lobby.company.color;
            lobby.company.logo = Logo::Ready { icon, color };
            lobby.selected = clicked;
        }
        Action::Tint(color) => {
            lobby.company.color = color;
            // своей картинке цвет не нужен: он меняет только готовые значки
            if let Logo::Ready { icon, .. } = lobby.company.logo {
                lobby.company.logo = Logo::Ready { icon, color };
            }
            lobby.selected = clicked;
        }
        Action::Upload => {
            lobby.company.picking.get_or_insert_with(pick);
            lobby.selected = clicked;
        }
        Action::AskErase(slot) => {
            lobby.erase = Some(erase::Erase::ask(slot));
            lobby.go(Page::Erase);
        }
        Action::Erase => lobby.erase.iter_mut().for_each(erase::Erase::start),
        Action::Sheet => {
            let count = lobby.catalog.as_ref().map_or(1, Catalog::sheets);
            lobby.sheet = (lobby.sheet + 1) % count;
        }
        Action::Select(slot) => {
            play(&mut commands, &mut lobby, slot, None, Friends::Closed);
        }
        Action::Default | Action::Start => {
            let setup = if action == Action::Default {
                Setup::default()
            } else {
                let mut s = lobby.setup;
                if lobby.same_cash {
                    s.bot_cash = s.start_cash;
                }
                s
            };
            let free = lobby.catalog.as_ref().map(|c| c.free);
            let profile = &lobby.network.profile;
            let ready = setup.checked();
            let ready = ready.and_then(|s| Ok((s, lobby.company.checked(profile)?)));
            match (free, ready) {
                (Some(slot), Ok(new)) => {
                    play(&mut commands, &mut lobby, slot, Some(new), Friends::Closed);
                }
                (None, _) => lobby.go(Page::Home),
                (_, Err(e)) => lobby.message = Some(e),
            }
        }
        Action::Custom => lobby.go(Page::Custom),
        // щелчок выбирает строку ввода, Enter переходит к следующей
        Action::Type(_) if clicked == lobby.selected && keys.just_pressed(KeyCode::Enter) => {
            lobby.selected = (clicked + 1) % count;
        }
        Action::Type(_) => lobby.selected = clicked,
        Action::Host(slot) => match lobby.network.profile.save() {
            Ok(()) => play(&mut commands, &mut lobby, slot, None, Friends::Host),
            Err(e) => lobby.message = Some(e),
        },
        Action::Named => {
            let lobby = &mut *lobby;
            let company = match lobby.company.accept(&lobby.network.profile) {
                Ok(company) => company,
                Err(e) => {
                    lobby.message = Some(e);
                    lobby.selected = 0;
                    return;
                }
            };
            match lobby.company.next {
                Next::Setup => lobby.go(Page::Setup),
                Next::Join => lobby.go(Page::Join),
                Next::Host => {
                    let free = lobby.catalog.as_ref().map(|c| c.free);
                    match (free, lobby.network.profile.save()) {
                        (Some(slot), Ok(())) => {
                            let new = Some((Setup::default_for(Mode::Network), company));
                            play(&mut commands, lobby, slot, new, Friends::Host);
                        }
                        (None, _) => lobby.go(Page::Home),
                        (_, Err(e)) => lobby.message = Some(e),
                    }
                }
            }
        }
        Action::Found(i) => {
            if let Some(game) = lobby.network.found.get(i) {
                lobby.network.profile.address = game.addr.to_string();
                // сразу к коду: он в списке через строку адреса
                lobby.selected = friends::shown(&lobby.network.found) + 1;
            }
        }
        Action::Join => match friends::join(&mut lobby.network) {
            // негодное название — не повод не пускать: его поправят на странице компании
            Ok(friends) => match lobby.company.checked(&lobby.network.profile) {
                Ok(company) => {
                    let new = Some((Setup::default(), company));
                    play(&mut commands, &mut lobby, Slot::FIRST, new, friends);
                }
                Err(e) => lobby.message = Some(e),
            },
            Err(e) => lobby.message = Some(e),
        },
        Action::Strong => {
            let total = lobby.setup.bots.total();
            let max = Lineup::max_strong(total);
            let now = usize::from(lobby.setup.bots.strong.clamp(1, max) - 1);
            let strong = cycle(now, usize::from(max), step) as u8 + 1;
            lobby.setup.bots = Lineup::with_strong(Mode::Single, total, strong);
        }
        Action::Cash => {
            let now = CASH.iter().position(|&c| c == lobby.setup.start_cash);
            lobby.setup.start_cash = CASH[cycle(now.unwrap_or(2), CASH.len(), step)];
        }
        Action::BotCash => {
            // вариант 0 — «как у игрока», дальше суммы по порядку
            let now = if lobby.same_cash {
                0
            } else {
                CASH.iter()
                    .position(|&c| c == lobby.setup.bot_cash)
                    .map_or(0, |i| i + 1)
            };
            let next = cycle(now, CASH.len() + 1, step);
            lobby.same_cash = next == 0;
            if next > 0 {
                lobby.setup.bot_cash = CASH[next - 1];
            }
        }
        Action::Good | Action::Bad => {
            let events = &mut lobby.setup.events;
            let f = if action == Action::Good {
                &mut events.good
            } else {
                &mut events.bad
            };
            *f = Frequency::ALL[cycle(*f as usize, Frequency::ALL.len(), step)];
        }
        Action::Pref(pref) => lobby.draft.turn(pref, step),
        Action::Language => {
            lobby.draft.turn(Pref::Language, step);
            *prefs = lobby.draft;
            if let Err(e) = prefs.save() {
                lobby.message = Some(phrase!(
                    "Не удалось записать настройки. {reason}",
                    reason = e
                ));
            }
        }
        Action::Apply => {
            if let Err(e) = lobby.draft.save() {
                lobby.message = Some(phrase!(
                    "Не удалось записать настройки. {reason}",
                    reason = e
                ));
                return;
            }
            *prefs = lobby.draft;
            if lobby.launcher.is_none() {
                prefs.show(&mut window);
            }
            lobby.go(Page::Home);
        }
        Action::Update | Action::StopUpdate | Action::CheckUpdate => {
            lobby.selected = 0;
            let Some(updates) = &mut lobby.updates else {
                return;
            };
            match action {
                Action::Update => updates.install(),
                Action::CheckUpdate => updates.check(),
                _ => {
                    updates.stop();
                }
            }
        }
        Action::Exit => {
            exit.write(AppExit::Success);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packaged_game_keeps_saves_beside_itself_or_where_told() {
        let folder = std::env::temp_dir().join(format!("di-package-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/models")).unwrap();
        assert_eq!(packaged_saves(&folder), None);
        fs::write(folder.join("assets/models/catalog.json"), "{}").unwrap();
        assert_eq!(packaged_saves(&folder), Some(folder.join("saves")));
        let other = std::env::temp_dir().join("партии");
        fs::write(folder.join("saves.txt"), format!("{}\r\n", other.display())).unwrap();
        assert_eq!(packaged_saves(&folder), Some(other));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn old_settings_keep_their_values_and_presets_round_trip() {
        let mut prefs: Preferences = serde_json::from_str(r#"{"shadows":false,"size":2}"#).unwrap();
        assert_eq!(prefs.quality, Quality::High);
        assert_eq!(prefs.size(), (1920, 1080));
        assert!(!prefs.shadows);
        for quality in [
            Quality::Medium,
            Quality::Low,
            Quality::Minimal,
            Quality::High,
        ] {
            prefs.quality = prefs.quality.next();
            assert_eq!(prefs.quality, quality);
            let saved = serde_json::to_vec(&prefs).unwrap();
            assert_eq!(
                serde_json::from_slice::<Preferences>(&saved).unwrap(),
                prefs
            );
        }
    }

    #[test]
    fn sound_settings_survive_and_old_files_get_the_original_volume() {
        let old: Preferences =
            serde_json::from_str(r#"{"size":1,"fullscreen":true,"vsync":false}"#).unwrap();
        assert!(old.sound && old.fullscreen && !old.vsync);
        assert_eq!((old.music_level(), old.sound_level()), (0.5, 0.7));
        assert_eq!(old.sensitivity(), 1.0);
        let new = Preferences {
            music: louder(100, 1),
            effects: louder(0, -1),
            ..old
        };
        assert_eq!((new.music, new.effects), (0, 100));
        assert_eq!((louder(50, 1), louder(50, -1)), (60, 40));
        let saved = serde_json::to_vec(&new).unwrap();
        assert_eq!(serde_json::from_slice::<Preferences>(&saved).unwrap(), new);
        let off = Preferences {
            sound: false,
            ..new
        };
        assert_eq!((off.music_level(), off.sound_level()), (0.0, 0.0));
    }

    fn test_app(mode: LobbyPlugin) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_asset::<Image>()
            .init_resource::<UiScale>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(mode);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app
    }

    fn menu_app() -> App {
        let mut app = test_app(LobbyPlugin::Game);
        app.world_mut().resource_mut::<Lobby>().catalog = Some(Catalog::new(Vec::new()));
        app.update();
        app
    }

    #[test]
    fn custom_setup_reaches_the_game() {
        let mut app = menu_app();
        // Новая игра → Ваша компания → Свои настройки
        key(&mut app, KeyCode::Enter);
        name_company(&mut app, "Две сосны");
        for k in [KeyCode::ArrowDown, KeyCode::Enter] {
            key(&mut app, k);
        }
        assert_eq!(app.world().resource::<Lobby>().page, Page::Custom);
        // сильных: 4 → 6, капитал  000 →  000, капитал ботов →  000
        for k in [
            KeyCode::ArrowRight,
            KeyCode::ArrowRight,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
        ] {
            key(&mut app, k);
        }
        // хорошие события чаще, плохих нет
        for k in [
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
            KeyCode::ArrowDown,
            KeyCode::ArrowRight,
            KeyCode::ArrowRight,
        ] {
            key(&mut app, k);
        }
        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        let company = app.world().resource::<Play>().company.clone().unwrap();
        assert_eq!(company.name.as_deref(), Some("Две сосны"));
        // вправо по значкам и по цветам
        assert_eq!(company.logo, Logo::Ready { icon: 2, color: 1 });
        let s = app.world().resource::<Play>().setup;
        assert_eq!((s.bots.strong, s.bots.medium, s.bots.weak), (6, 5, 1));
        assert_eq!((s.start_cash, s.bot_cash), (250_000.0, 100_000.0));
        assert_eq!(
            (s.events.good, s.events.bad),
            (Frequency::Often, Frequency::Never)
        );
    }

    fn key(app: &mut App, key: KeyCode) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        input.press(key);
        app.update();
    }

    fn write(app: &mut App, text: &str) {
        use bevy::input::{
            ButtonState,
            keyboard::{Key, KeyboardInput},
        };
        for c in text.chars() {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::F24,
                logical_key: Key::Character(c.to_string().into()),
                state: ButtonState::Pressed,
                text: Some(c.to_string().into()),
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        key(app, KeyCode::F24);
    }

    /// Страница «Ваша компания»: набрать название, выбрать третий значок и второй цвет.
    fn name_company(app: &mut App, name: &str) {
        use KeyCode::{ArrowDown, ArrowRight, Enter};
        assert_eq!(app.world().resource::<Lobby>().page, Page::Company);
        write(app, name);
        // «Загрузить свой», затем ряд значков
        for k in [ArrowDown, ArrowDown, ArrowRight, ArrowRight, Enter] {
            key(app, k);
        }
        for k in [ArrowDown, ArrowRight, Enter, ArrowDown, Enter] {
            key(app, k);
        }
    }

    #[test]
    fn a_bad_company_name_does_not_start_the_game() {
        let mut app = menu_app();
        key(&mut app, KeyCode::Enter);
        // стереть название по умолчанию и ничего не набрать
        app.world_mut().resource_mut::<Lobby>().company.name = Some(String::new());
        name_company(&mut app, " ");
        let lobby = app.world().resource::<Lobby>();
        assert_eq!((lobby.page, lobby.selected), (Page::Company, 0));
        assert_eq!(lobby.message, Some(Key("Введите название компании").into()));
        write(&mut app, "Медный всадник, который не помещается");
        let lobby = app.world_mut().resource::<Lobby>();
        let typed = lobby.company.name.as_ref().unwrap();
        assert_eq!(typed.chars().count(), di_core::naming::NAME);
        key(&mut app, KeyCode::Escape);
        assert_eq!(app.world().resource::<Lobby>().page, Page::Home);
    }

    #[test]
    fn deleting_asks_first_and_cancel_is_the_default() {
        let mut app = test_app(LobbyPlugin::Game);
        let slot = |n| Slot::from_number(n).unwrap();
        let mut broken = slots::ready(9);
        broken.game = Err(Phrase::raw("Старый формат"));
        let saves = vec![(slot(1), slots::ready(5)), (slot(2), broken)];
        let mut lobby = app.world_mut().resource_mut::<Lobby>();
        lobby.catalog = Some(Catalog::new(saves));
        lobby.go(Page::Load);
        app.update();
        // партию старого формата можно только удалить
        assert!(!has_action(&mut app, Action::Select(slot(2))));
        for slot in [slot(1), slot(2)] {
            assert!(has_action(&mut app, Action::AskErase(slot)));
        }
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.world().resource::<Lobby>().page, Page::Erase);
        assert!(has_action(&mut app, Action::Erase));
        key(&mut app, KeyCode::Enter);
        let lobby = app.world().resource::<Lobby>();
        assert_eq!(lobby.page, Page::Load);
        assert_eq!(lobby.catalog.as_ref().unwrap().list.len(), 2);
    }

    #[test]
    fn a_friend_types_the_address_and_the_code() {
        let mut app = menu_app();
        app.world_mut().resource_mut::<Lobby>().network.profile = Profile::default();
        app.world_mut().resource_mut::<Lobby>().go(Page::Join);
        app.update();
        let join = |app: &mut App| {
            for k in [KeyCode::ArrowUp, KeyCode::ArrowUp, KeyCode::Enter] {
                key(app, k);
            }
        };
        let lobby = app.world().resource::<Lobby>();
        let bob = Profile {
            name: "Боб".into(),
            ..Profile::default()
        };
        // страницу «Ваша компания» ещё не открывали
        assert_eq!(lobby.company.shown(&bob), "Компания Боб");
        // без имени и адреса не пускает
        join(&mut app);
        let lobby = app.world().resource::<Lobby>();
        assert_eq!(lobby.message, Some(Key("Введите имя игрока").into()));
        app.world_mut().resource_mut::<Lobby>().network.profile.name = "Боб".into();
        for k in [KeyCode::ArrowUp; 3] {
            key(&mut app, k);
        }
        write(&mut app, "10.0.0.7");
        key(&mut app, KeyCode::ArrowDown);
        write(&mut app, "abcd-efgh-лишнее");
        let lobby = app.world().resource::<Lobby>();
        assert_eq!(lobby.network.profile.address, "10.0.0.7");
        assert_eq!(lobby.network.code, "abcd-efgh");
        assert!(!app.world().contains_resource::<Play>());
        let mut network = std::mem::take(&mut app.world_mut().resource_mut::<Lobby>().network);
        let friends = friends::checked(&mut network).unwrap();
        assert!(matches!(friends, Friends::Join { address, .. } if address == "10.0.0.7"));
    }

    fn has_action(app: &mut App, action: Action) -> bool {
        let world = app.world_mut();
        world
            .query::<&screen::Button>()
            .iter(world)
            .any(|b| b.action == action)
    }

    #[test]
    fn launcher_switches_games_and_only_empire_can_start() {
        let mut app = test_app(LobbyPlugin::Launcher);
        app.update();
        assert!(app.world().resource::<Lobby>().can_run());
        assert!(has_action(&mut app, Action::Run));
        assert!(!app.world().resource::<Lobby>().needs_catalog());
        key(&mut app, KeyCode::Digit2);
        let lobby = app.world().resource::<Lobby>();
        assert_eq!(lobby.launcher, Some(Title::Iskromir));
        assert!(!lobby.can_run());
        assert!(!has_action(&mut app, Action::Run));
        assert!(!has_action(&mut app, Action::Page(Page::Settings)));
        let world = app.world_mut();
        assert!(world.query::<&Text>().iter(world).any(|t| t.0 == "СКОРО"));
        key(&mut app, KeyCode::Enter);
        assert!(app.should_exit().is_none());
        assert!(!app.world().contains_resource::<Play>());
        assert_ne!(app.world().resource::<Lobby>().rotation, 0.);
        key(&mut app, KeyCode::Digit1);
        assert!(has_action(&mut app, Action::Run));
        assert!(has_action(&mut app, Action::Page(Page::Settings)));
        assert_eq!(app.world().resource::<Lobby>().rotation, 0.);
        key(&mut app, KeyCode::ArrowRight);
        assert!(app.world().resource::<Lobby>().rotation > 0.);
    }

    #[test]
    fn changing_games_leaves_unapplied_settings_behind() {
        let mut app = test_app(LobbyPlugin::Launcher);
        app.update();
        let saved = *app.world().resource::<Preferences>();
        let mut lobby = app.world_mut().resource_mut::<Lobby>();
        lobby.go(Page::Settings);
        app.update();
        assert!(!app.world().resource::<Lobby>().can_run());
        // первая строка — язык, а он общий с тестами, которые идут рядом
        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        assert_ne!(app.world().resource::<Lobby>().draft, saved);
        key(&mut app, KeyCode::Digit2);
        let lobby = app.world().resource::<Lobby>();
        assert_eq!(lobby.page, Page::Home);
        assert_eq!(lobby.draft, saved);
        assert_eq!(*app.world().resource::<Preferences>(), saved);
        assert!(!has_action(&mut app, Action::Apply));
    }

    #[test]
    fn new_game_takes_a_free_number_and_removes_menu() {
        let mut app = test_app(LobbyPlugin::Game);
        let slot = |n| Slot::from_number(n).unwrap();
        // занятых больше трёх, занят и номер повреждённой партии
        let mut saves: Vec<_> = [1, 2, 4, 5, 6, 7, 8]
            .map(|n| (slot(n), slots::ready(u64::from(n))))
            .into();
        saves[1].1.game = Err(Phrase::raw("Файл повреждён"));
        app.world_mut().resource_mut::<Lobby>().catalog = Some(Catalog::new(saves));
        app.update();
        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        name_company(&mut app, "Ё");
        assert_eq!(app.world().resource::<Lobby>().page, Page::Setup);
        key(&mut app, KeyCode::Enter);
        let play = app.world().resource::<Play>();
        assert!(play.new_game);
        assert_eq!(play.slot, slot(3));
        assert_eq!(play.setup, Setup::default());
        assert!(!app.world().contains_resource::<Lobby>());
        let world = app.world_mut();
        assert_eq!(world.query::<&screen::Button>().iter(world).count(), 0);
    }
}
