//! Окно загрузчика на чистом Win32: картинка, надписи, полоса хода и две кнопки.
//! Кнопки настоящие, поэтому работают Tab, Enter, пробел и программы чтения с экрана.
#![allow(unsafe_code)]

use di_lang::{Key, Phrase, tr};
use di_loader::sys::wide;
use std::{
    mem, ptr,
    sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicIsize, Ordering},
    },
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*, GdiPlus::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::SHCreateMemStream,
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Check,
    Update,
    Play,
}

type Button = (Key, Action);

/// Всё, что сейчас видно в окне.
#[derive(Default)]
pub struct View {
    pub title: Phrase,
    pub text: Phrase,
    pub progress: Option<f32>,
    pub failed: bool,
    pub main: Option<Button>,
    pub second: Option<Button>,
}

static VIEW: Mutex<View> = Mutex::new(View {
    title: Phrase::EMPTY,
    text: Phrase::EMPTY,
    progress: None,
    failed: false,
    main: None,
    second: None,
});
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static WORK: OnceLock<fn(Action)> = OnceLock::new();
/// `GpImage` картинки: живёт, пока живёт программа.
static BACK: AtomicIsize = AtomicIsize::new(0);

const REFRESH: u32 = WM_APP;
/// Номер главной кнопки — IDOK: её нажимает Enter.
const MAIN: i32 = IDOK;
const SECOND: i32 = 3;

// Размеры — в точках при масштабе Windows 100 %.
const WIDTH: i32 = 800;
const HEIGHT: i32 = 450;
const LEFT: i32 = 40;
const MAIN_BOX: [i32; 4] = [LEFT, 350, 220, 58];
const SECOND_BOX: [i32; 4] = [LEFT + 234, 350, 160, 58];
const BAR: [i32; 4] = [LEFT, 372, WIDTH - LEFT * 2, 12];

// Цвета лаунчера игры.
const IVORY: u32 = 0xFFF8_F3E4;
const GOLD: u32 = 0xFFEF_C16F;
const DIM: u32 = 0xFFC3_CBD3;
const ALARM: u32 = 0xFFFF_A890;

pub fn show(view: View) {
    *state() = view;
    // SAFETY: сообщение можно посылать из любого потока, окну, которого нет, — тоже.
    unsafe { PostMessageW(handle(), REFRESH, 0, 0) };
}

pub fn close() {
    // SAFETY: как в `show`.
    unsafe { PostMessageW(handle(), WM_CLOSE, 0, 0) };
}

fn state() -> MutexGuard<'static, View> {
    VIEW.lock().unwrap_or_else(PoisonError::into_inner)
}

fn handle() -> HWND {
    WINDOW.load(Ordering::Relaxed) as HWND
}

/// Действия идут в своём потоке, чтобы окно не замирало.
fn start(action: Action) {
    if let Some(&work) = WORK.get() {
        thread::spawn(move || work(action));
    }
}

/// Показывает окно и начинает с проверки обновлений. Возвращается, когда окно закрыли.
pub fn run(work: fn(Action)) {
    let _ = WORK.set(work);
    let font = include_bytes!("../../../assets/fonts/FiraSans-Bold.ttf");
    let back = include_bytes!("../back.jpg");
    // SAFETY: обычное создание окна; строки и структуры живут до конца вызовов.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let fonts = 0;
        AddFontMemResourceEx(font.as_ptr().cast(), font.len() as u32, ptr::null(), &fonts);
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..mem::zeroed()
        };
        GdiplusStartup(&mut 0, &input, ptr::null_mut());
        let mut image = ptr::null_mut();
        let stream = SHCreateMemStream(back.as_ptr(), back.len() as u32);
        GdipLoadImageFromStream(stream, &mut image);
        BACK.store(image as isize, Ordering::Relaxed);

        let instance = GetModuleHandleW(ptr::null());
        let class = wide("DenezhnayaImperiyaLoader");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            // Номер 1 — значок из `loader.rc`.
            hIcon: LoadIconW(instance, ptr::without_provenance(1)),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..mem::zeroed()
        });
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let dpi = GetDpiForSystem();
        let mut size = RECT {
            left: 0,
            top: 0,
            right: scale(WIDTH, dpi),
            bottom: scale(HEIGHT, dpi),
        };
        AdjustWindowRectExForDpi(&mut size, style, 0, 0, dpi);
        let (width, height) = (size.right - size.left, size.bottom - size.top);
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            wide(&tr!("Денежная империя")).as_ptr(),
            style,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        WINDOW.store(window as isize, Ordering::Relaxed);
        let dark = 1_i32;
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            4,
        );
        for id in [MAIN, SECOND] {
            CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                ptr::null(),
                WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
                0,
                0,
                0,
                0,
                window,
                ptr::without_provenance_mut(id as usize),
                instance,
                ptr::null(),
            );
        }
        place_buttons(window);
        start(Action::Check);
        ShowWindow(window, SW_SHOWNORMAL);

        let mut message = mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

fn scale(points: i32, dpi: u32) -> i32 {
    points * dpi as i32 / 96
}

/// Прямоугольник `[x, y, ширина, высота]` в точках экрана.
fn area(points: [i32; 4], dpi: u32) -> RECT {
    let [x, y, w, h] = points;
    RECT {
        left: scale(x, dpi),
        top: scale(y, dpi),
        right: scale(x + w, dpi),
        bottom: scale(y + h, dpi),
    }
}

unsafe fn place_buttons(window: HWND) {
    // SAFETY: окно своё и живо.
    unsafe {
        let dpi = GetDpiForWindow(window);
        for (id, points) in [(MAIN, MAIN_BOX), (SECOND, SECOND_BOX)] {
            let r = area(points, dpi);
            MoveWindow(
                GetDlgItem(window, id),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                1,
            );
        }
    }
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: окно передаёт Windows; `lparam` — указатель только в тех сообщениях, где так задумано.
    unsafe {
        match message {
            REFRESH => refresh(window),
            WM_COMMAND => {
                let mut id = (wparam & 0xFFFF) as i32;
                // Enter приходит как IDOK, даже если выбрана вторая кнопка.
                if id == MAIN && lparam == 0 && GetFocus() == GetDlgItem(window, SECOND) {
                    id = SECOND;
                }
                let action = {
                    let mut view = state();
                    let button = match id {
                        MAIN => view.main,
                        SECOND => view.second,
                        _ => None,
                    };
                    if button.is_some() {
                        // Второй щелчок по той же кнопке уже ничего не запустит.
                        (view.main, view.second) = (None, None);
                    }
                    button
                };
                if let Some((_, action)) = action {
                    start(action);
                }
            }
            WM_DRAWITEM => draw_button(&*(lparam as *const DRAWITEMSTRUCT)),
            WM_PAINT => paint(window),
            WM_ERASEBKGND => return 1,
            WM_DPICHANGED => {
                let r = &*(lparam as *const RECT);
                SetWindowPos(
                    window,
                    ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                place_buttons(window);
                InvalidateRect(window, ptr::null(), 0);
            }
            // Закрыть можно в любой момент: незаконченное вернёт на место следующий запуск.
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    0
}

unsafe fn refresh(window: HWND) {
    let (caption, buttons) = {
        let view = state();
        let caption = match view.progress {
            Some(done) => format!("{:.0} % · {}", done * 100., view.title),
            None => tr!("Денежная империя · {title}", title = &view.title),
        };
        (caption, [(MAIN, view.main), (SECOND, view.second)])
    };
    // SAFETY: окно своё; замок уже отпущен, поэтому ответные сообщения не застрянут.
    unsafe {
        SetWindowTextW(window, wide(&caption).as_ptr());
        for (id, button) in buttons {
            let item = GetDlgItem(window, id);
            if let Some((name, _)) = button {
                SetWindowTextW(item, wide(&name.to_string()).as_ptr());
                ShowWindow(item, SW_SHOWNA);
                InvalidateRect(item, ptr::null(), 0);
            } else {
                ShowWindow(item, SW_HIDE);
            }
        }
        if buttons[0].1.is_some() && GetActiveWindow() == window {
            SetFocus(GetDlgItem(window, MAIN));
        }
        InvalidateRect(window, ptr::null(), 0);
    }
}

unsafe fn paint(window: HWND) {
    // SAFETY: все объекты рисования созданы здесь и здесь же освобождены.
    unsafe {
        let mut info = mem::zeroed();
        let screen = BeginPaint(window, &mut info);
        let mut client = mem::zeroed();
        GetClientRect(window, &mut client);
        // Рисуем в памяти и переносим готовое: полоса хода не мигает.
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
        let before = SelectObject(dc, bitmap);

        let dpi = GetDpiForWindow(window);
        let view = state();
        let brush = Brush::new(dc);
        brush.back(dpi, 0, 0);
        if let Some(done) = view.progress {
            let mut bar = area(BAR, dpi);
            brush.plate(&bar, 6, dpi, 0xB006_101A, 0xFF53_A4B1, 1);
            let full = bar.right - bar.left;
            // Уже высоты полоса не бывает: иначе не выйдут круглые концы.
            let width = (full as f32 * done.clamp(0., 1.)) as i32;
            bar.right = bar.left + width.max(bar.bottom - bar.top);
            brush.plate(&bar, 6, dpi, GOLD, GOLD, 1);
        }
        drop(brush);
        let width = WIDTH - LEFT * 2;
        let wrap = DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX | DT_END_ELLIPSIS;
        text(
            dc,
            &tr!("Денежная империя"),
            [LEFT, 38, width, 60],
            42,
            GOLD,
            wrap,
            dpi,
        );
        let color = if view.failed { ALARM } else { IVORY };
        text(
            dc,
            &view.title.to_string(),
            [LEFT, 150, width, 44],
            28,
            color,
            wrap,
            dpi,
        );
        text(
            dc,
            &view.text.to_string(),
            [LEFT, 200, 470, 130],
            18,
            DIM,
            wrap,
            dpi,
        );
        drop(view);

        BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, before);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(window, &info);
    }
}

unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    // SAFETY: `item` дала Windows, контекст рисования годен до конца сообщения.
    unsafe {
        let dpi = GetDpiForWindow(item.hwndItem);
        let main = item.CtlID == MAIN as u32;
        let points = if main { MAIN_BOX } else { SECOND_BOX };
        let brush = Brush::new(item.hDC);
        // Под скруглёнными углами видна картинка окна.
        brush.back(dpi, scale(points[0], dpi), scale(points[1], dpi));
        let (mut fill, border) = if main {
            (0xFFA7_4213, 0xFFFF_B34C)
        } else {
            (0xE60C_1C2A, 0xFF53_A4B1)
        };
        if item.itemState & ODS_SELECTED != 0 {
            fill = if main { 0xFF7E_3009 } else { 0xFF06_101A };
        }
        let focused = item.itemState & ODS_FOCUS != 0;
        let (border, thick) = if focused { (IVORY, 3) } else { (border, 2) };
        brush.plate(&item.rcItem, 7, dpi, fill, border, thick);
        drop(brush);
        let mut name = [0; 64];
        let length = GetWindowTextW(item.hwndItem, name.as_mut_ptr(), 64) as usize;
        text(
            item.hDC,
            &String::from_utf16_lossy(&name[..length]),
            [0, 0, points[2], points[3]],
            22,
            IVORY,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            dpi,
        );
    }
}

unsafe fn text(
    dc: HDC,
    text: &str,
    points: [i32; 4],
    size: i32,
    color: u32,
    format: DRAW_TEXT_FORMAT,
    dpi: u32,
) {
    let mut rect = area(points, dpi);
    let [_, r, g, b] = color.to_be_bytes();
    // SAFETY: строки живут до конца функции, шрифт убран из `dc` перед удалением.
    unsafe {
        let font = CreateFontW(
            -scale(size, dpi),
            0,
            0,
            0,
            FW_BOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Fira Sans").as_ptr(),
        );
        let before = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, u32::from_le_bytes([r, g, b, 0]));
        DrawTextW(dc, wide(text).as_ptr(), -1, &mut rect, format);
        SelectObject(dc, before);
        DeleteObject(font);
    }
}

/// GDI+ поверх обычного контекста: картинка и сглаженные плашки.
struct Brush(*mut GpGraphics);

impl Brush {
    unsafe fn new(dc: HDC) -> Self {
        let mut graphics = ptr::null_mut();
        // SAFETY: контекст жив дольше `Brush`: так его создают обе функции выше.
        unsafe {
            GdipCreateFromHDC(dc, &mut graphics);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHighQuality);
        }
        Self(graphics)
    }

    unsafe fn back(&self, dpi: u32, x: i32, y: i32) {
        let image = BACK.load(Ordering::Relaxed) as *mut GpImage;
        // SAFETY: картинка не освобождается, нулевой указатель GDI+ отвергает сама.
        unsafe {
            GdipDrawImageRectI(self.0, image, -x, -y, scale(WIDTH, dpi), scale(HEIGHT, dpi));
        }
    }

    unsafe fn plate(&self, r: &RECT, round: i32, dpi: u32, fill: u32, border: u32, thick: i32) {
        let line = scale(thick, dpi).max(1) as f32;
        let d = (scale(round, dpi) * 2) as f32 - line;
        let (x, y) = (r.left as f32 + line / 2., r.top as f32 + line / 2.);
        let (right, bottom) = (r.right as f32 - line / 2., r.bottom as f32 - line / 2.);
        // SAFETY: кисть, перо и контур созданы и удалены здесь.
        unsafe {
            let mut path = ptr::null_mut();
            GdipCreatePath(FillModeAlternate, &mut path);
            GdipAddPathArc(path, x, y, d, d, 180., 90.);
            GdipAddPathArc(path, right - d, y, d, d, 270., 90.);
            GdipAddPathArc(path, right - d, bottom - d, d, d, 0., 90.);
            GdipAddPathArc(path, x, bottom - d, d, d, 90., 90.);
            GdipClosePathFigure(path);
            let mut inside = ptr::null_mut();
            GdipCreateSolidFill(fill, &mut inside);
            GdipFillPath(self.0, inside.cast(), path);
            GdipDeleteBrush(inside.cast());
            let mut pen = ptr::null_mut();
            GdipCreatePen1(border, line, UnitPixel, &mut pen);
            GdipDrawPath(self.0, pen, path);
            GdipDeletePen(pen);
            GdipDeletePath(path);
        }
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: создан в `new`, удаляется один раз.
        unsafe { GdipDeleteGraphics(self.0) };
    }
}
