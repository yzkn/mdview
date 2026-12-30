//! メニューの階層（v3 R-05）。
//!
//! - **下の階層は横へ開く別の欄**に出す（2 段まで）。いままでは、その場で縦に差し込んでいた
//! - 下の階層の欄は、上の階層の欄の右に、見出しの行の高さに揃えて出す。**窓の右端にかかるときは左へ開く**
//! - 乗ったら**少し待ってから**開く・切り替える（斜めに動かして下の階層へ向かう間に閉じない）。押せばすぐ開く
//! - キーボード: `↑` `↓` で動く・`→` で開く（下の階層が無ければ右のメニューへ）・`←` で閉じる（上の階層なら左のメニューへ）・
//!   `Enter` で押す・`Esc` で 1 段戻る。いまいる行に色を付ける。割り当て文字は、開いている欄の中から選ぶ
//!
//! - **窓に入りきらない欄は巻き上げられる**（v3.5.1）。スクロールバーは出さず、入りきらないときだけ欄の上端・下端に
//!   `▲` `▼` の行を出す（Firefox のメニューと同じ）。乗っている間は送り続け、押せば数行送る。ホイールでも送れる。
//!   キーボードで動いたら、いまいる行が見えるところまで送る
//!
//! 行の高さは決め打ちにする（見出しの行の縦の位置を計算で求めるため）

use std::time::{Duration, Instant};

use iced::widget::{button, column, container, mouse_area, row, text};
use iced::{Element, Length, Task};

use super::menu::{self, Item, Menu, Submenu};
use super::{access_label, fluent, menu_width, App, MENU_BAR_HEIGHT};
use crate::render::Message;

/// 押せる行の高さ（見た目の組から。v3 R-07）
fn row_height() -> f32 {
    super::look::current().menu_row
}
/// 区切り線の行の高さ
const SEPARATOR: f32 = 9.0;
/// 見出しの行の高さ
const HEADING: f32 = 24.0;
/// 行の間
const SPACING: f32 = 1.0;
/// 欄の内側の余白
const PAD: f32 = 6.0;
/// 窓の下端との間（欄をここで止める）
const EDGE: f32 = 8.0;
/// 巻き上げの `▲` `▼` の行の高さ（v3.5.1）
const ARROW: f32 = 16.0;
/// `▲` `▼` に乗っている間、刻み（50ms）ごとに送る量（行の高さに掛ける）
const HOVER_STEP: f32 = 0.6;
/// `▲` `▼` を押したときに送る行数
const PRESS_ROWS: f32 = 3.0;
/// 乗ってから開く・切り替えるまで待つ時間
pub const HOVER_DELAY: Duration = Duration::from_millis(300);

/// メニューを開いている間のキー
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
}

/// いまいる行（`sub` なら下の階層の欄。`index` は欄の項目の番号）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuCursor {
    pub sub: bool,
    pub index: usize,
}

fn height_of(item: &Item) -> f32 {
    match item {
        Item::Separator => SEPARATOR,
        Item::Heading(_) => HEADING,
        _ => row_height(),
    }
}

fn selectable(item: &Item) -> bool {
    matches!(
        item,
        Item::Action { enabled: true, .. } | Item::Fold { enabled: true, .. }
    )
}

/// 欄 1 つの高さ（行の高さと間の和に、内側の余白）
fn panel_height(items: &[Item]) -> f32 {
    let rows: f32 = items.iter().map(height_of).sum();
    rows + SPACING * items.len().saturating_sub(1) as f32 + PAD * 2.0
}

/// `index` の行の上端（欄の中身の上端から。内側の余白は含めない）
fn row_top(items: &[Item], index: usize) -> f32 {
    items[..index.min(items.len())]
        .iter()
        .map(|item| height_of(item) + SPACING)
        .sum()
}

/// 欄を巻き上げる部品の名前（v3.5.1）
fn scroll_id(sub: bool) -> iced::widget::Id {
    iced::widget::Id::new(if sub { "menu-sub" } else { "menu-main" })
}

/// 欄の高さを窓に収める（v3.5.1）。**入りきらなければ `room` に縮め、中を巻き上げる**
fn fit_height(items: &[Item], room: f32) -> f32 {
    panel_height(items).min(room.max(row_height() * 3.0 + PAD * 2.0))
}

/// 巻き上げる欄で、行の見える高さ（上下の `▲` `▼` の行を除く。v3.5.1）
fn viewport(height: f32) -> f32 {
    (height - PAD * 2.0 - ARROW * 2.0).max(row_height())
}

/// 巻き上げられる上限（中身の高さから見える高さを引いたもの）
fn max_scroll(items: &[Item], height: f32) -> f32 {
    (panel_height(items) - PAD * 2.0 - viewport(height)).max(0.0)
}

/// 下の階層の欄の上端（上の階層の欄の上端から）。見出しの行に揃え、**窓の下端からはみ出すなら上へずらす**
fn sub_top(row: f32, sub_height: f32, room: f32) -> f32 {
    row.min(room - sub_height).max(0.0)
}

/// 右クリックのメニューの左上。押した所から右下へ開き、**窓からはみ出すなら左・上へ開く**。
/// それでも入らなければ窓の端に付ける
fn context_origin(at: iced::Point, panel: iced::Size, window: iced::Size) -> (f32, f32) {
    const EDGE: f32 = 4.0;
    let place = |at: f32, size: f32, room: f32| {
        if at + size <= room - EDGE {
            at
        } else if at - size >= 0.0 {
            at - size
        } else {
            (room - EDGE - size).max(0.0)
        }
    };
    (
        place(at.x, panel.width, window.width),
        place(at.y, panel.height, window.height),
    )
}

/// 下の階層の中身は字下げしない（いままでの折りたたみの中身は字下げの印を持つ）
fn unindent(items: Vec<Item>) -> Vec<Item> {
    items
        .into_iter()
        .map(|item| match item {
            Item::Action {
                label,
                accel,
                message,
                enabled,
                checked,
                access,
                tooltip,
                ..
            } => Item::Action {
                label,
                accel,
                message,
                enabled,
                checked,
                indent: false,
                access,
                tooltip,
            },
            other => other,
        })
        .collect()
}

/// 下の階層の見出しの番号（`which` の見出しが上の階層の何番目か）
fn fold_index(items: &[Item], which: Submenu) -> Option<usize> {
    items.iter().position(|item| {
        matches!(item, Item::Fold { message: Message::ToggleSubmenu(open), .. } if *open == which)
    })
}

fn fold_of(item: &Item) -> Option<Submenu> {
    match item {
        Item::Fold {
            message: Message::ToggleSubmenu(which),
            ..
        } => Some(*which),
        _ => None,
    }
}

/// 次に押せる行（`step` は +1・-1。端で回る）
fn step(items: &[Item], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = items.len();
    if count == 0 {
        return None;
    }
    let mut at = from.unwrap_or(if forward { count - 1 } else { 0 });
    for _ in 0..count {
        at = if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        if selectable(&items[at]) {
            return Some(at);
        }
    }
    None
}

impl App {
    /// 開いているメニューの、上の階層の項目
    fn menu_main(&self, open: Menu) -> Vec<Item> {
        menu::items(open, self.menu_context())
    }

    /// 開いている下の階層（このメニューの中にあるものだけ）と、その中身
    fn menu_sub(&self, main: &[Item]) -> Option<(usize, Vec<Item>)> {
        let which = self.open_submenu?;
        let at = fold_index(main, which)?;
        Some((
            at,
            unindent(menu::submenu_items(which, self.menu_context())),
        ))
    }

    /// 開いているメニューの中身（本文の上に重ねる）
    pub(super) fn dropdown(&self, open: Menu) -> Element<'_, Message> {
        let index = Menu::ALL
            .iter()
            .position(|heading| *heading == open)
            .unwrap_or(0);
        let main = self.menu_main(open);
        let sub = self.menu_sub(&main);
        let main_width = menu_width::panel(&main);
        // **右クリックのメニューは押した所に出す。** 窓の右端・下端にかかるなら内側へ寄せる
        let (main_left, main_top) = self.menu_origin(open, &main);
        let main_left = if open.is_context() {
            main_left
        } else {
            6.0 + menu_width::heading_left(index)
        };
        // 窓の下端までの高さ（v3.5.1。これを超える欄は巻き上げる）
        let room = self.window_height - main_top - EDGE;
        let main_height = fit_height(&main, room);
        let main_scrolls = main_height < panel_height(&main);
        let main_panel = self.menu_panel(main, false, main_width, main_height);
        let Some((at, items)) = sub else {
            return column![
                iced::widget::Space::new().height(Length::Fixed(main_top)),
                row![
                    iced::widget::Space::new().width(Length::Fixed(main_left)),
                    main_panel
                ],
            ]
            .into();
        };
        // 見出しの行の縦の位置（その行の上の行の高さと間の和。上の階層を巻き上げていればその分を引き、`▲` の行の分を足す）
        let main_items = self.menu_main(open);
        let scrolled = if main_scrolls {
            self.menu_scroll.0 - ARROW
        } else {
            0.0
        };
        let sub_width = menu_width::panel(&items);
        let sub_height = fit_height(&items, room);
        let top = sub_top(row_top(&main_items, at) - scrolled, sub_height, room);
        let sub_panel = column![
            iced::widget::Space::new().height(Length::Fixed(top)),
            self.menu_panel(items, true, sub_width, sub_height)
        ];
        // **窓の右端にかかるなら左へ開く**
        let to_right = main_left + main_width + sub_width <= self.window_width - 4.0;
        let bar = if to_right {
            row![
                iced::widget::Space::new().width(Length::Fixed(main_left)),
                main_panel,
                sub_panel
            ]
        } else {
            row![
                iced::widget::Space::new().width(Length::Fixed((main_left - sub_width).max(0.0))),
                sub_panel,
                main_panel
            ]
        };
        column![
            iced::widget::Space::new().height(Length::Fixed(main_top)),
            bar
        ]
        .into()
    }

    /// 欄 1 つ（上の階層か下の階層）。`height` が中身より低ければ巻き上げられる欄にする（v3.5.1）
    fn menu_panel(
        &self,
        items: Vec<Item>,
        sub: bool,
        width: f32,
        height: f32,
    ) -> Element<'_, Message> {
        let scrolls = height < panel_height(&items);
        let max = max_scroll(&items, height);
        let cursor = self
            .menu_cursor
            .filter(|cursor| cursor.sub == sub)
            .map(|cursor| cursor.index);
        let open = self.open_submenu;
        let rows = items.into_iter().enumerate().map(|(index, item)| {
            let highlighted = cursor == Some(index)
                || (!sub && fold_of(&item).is_some() && fold_of(&item) == open);
            let row = menu_row(item, highlighted);
            mouse_area(row)
                .on_enter(Message::MenuHover { sub, index })
                .into()
        });
        let rows = column(rows).spacing(SPACING);
        let body: Element<'_, Message> = if scrolls {
            // **スクロールバーは出さない。** 上下の `▲` `▼` で送る（v3.5.1。Firefox のメニューと同じ）
            let scrolled = if sub {
                self.menu_scroll.1
            } else {
                self.menu_scroll.0
            };
            let list = fluent::scrollable(rows)
                .id(scroll_id(sub))
                .direction(iced::widget::scrollable::Direction::Vertical(
                    iced::widget::scrollable::Scrollbar::hidden(),
                ))
                .height(Length::Fixed(viewport(height)))
                .on_scroll(move |viewport| Message::MenuScrolled {
                    sub,
                    y: viewport.absolute_offset().y,
                });
            column![
                scroll_arrow(sub, true, scrolled > 0.5),
                list,
                scroll_arrow(sub, false, scrolled < max - 0.5),
            ]
            .into()
        } else {
            rows.into()
        };
        // **押せない所（区切り線・見出し・薄い項目・余白）を押しても閉じない**（v5.3.0。Windows の標準のメニューと同じ）。
        // ここで受けないと、後ろに敷いた「メニューの外」の受け口まで届いて閉じる
        iced::widget::opaque(
            container(body)
                .padding(PAD)
                .width(Length::Fixed(width))
                .style(fluent::menu),
        )
    }

    /// 欄を巻き上げた（v3.5.1）
    pub(super) fn menu_scrolled(&mut self, sub: bool, y: f32) {
        if sub {
            self.menu_scroll.1 = y;
        } else {
            self.menu_scroll.0 = y;
        }
    }

    /// 上の階層の欄の左上（右クリックのメニューは押した所。メニューバーのものはバーの下）
    fn menu_origin(&self, open: Menu, main: &[Item]) -> (f32, f32) {
        if open.is_context() {
            context_origin(
                self.context_at,
                iced::Size::new(
                    menu_width::panel(main),
                    fit_height(main, self.window_height - EDGE * 2.0),
                ),
                iced::Size::new(self.window_width, self.window_height),
            )
        } else {
            (0.0, MENU_BAR_HEIGHT)
        }
    }

    /// 欄の中身と高さ（`sub` なら下の階層の欄。開いていなければ `None`）
    fn menu_panel_size(&self, sub: bool) -> Option<(Vec<Item>, f32)> {
        let open = self.open_menu?;
        let main = self.menu_main(open);
        let room = self.window_height - self.menu_origin(open, &main).1 - EDGE;
        let items = if sub { self.menu_sub(&main)?.1 } else { main };
        let height = fit_height(&items, room);
        Some((items, height))
    }

    /// 欄を `delta` だけ送る（v3.5.1。`▲` `▼`）。端で止める
    fn menu_scroll_by(&mut self, sub: bool, delta: f32) -> Task<Message> {
        let Some((items, height)) = self.menu_panel_size(sub) else {
            return Task::none();
        };
        if height >= panel_height(&items) {
            return Task::none();
        }
        let now = if sub {
            self.menu_scroll.1
        } else {
            self.menu_scroll.0
        };
        let to = (now + delta).clamp(0.0, max_scroll(&items, height));
        if (to - now).abs() < 0.01 {
            return Task::none();
        }
        self.menu_scrolled(sub, to);
        iced::widget::operation::scroll_to(
            scroll_id(sub),
            iced::widget::operation::AbsoluteOffset {
                x: None,
                y: Some(to),
            },
        )
    }

    /// `▲` `▼` を押した（数行送る）
    pub(super) fn menu_arrow_press(&mut self, sub: bool, up: bool) -> Task<Message> {
        let step = row_height() * PRESS_ROWS;
        self.menu_scroll_by(sub, if up { -step } else { step })
    }

    /// `▲` `▼` に乗った・離れた（乗っている間は刻みごとに送る）
    pub(super) fn menu_arrow_hover(&mut self, arrow: Option<(bool, bool)>) {
        self.menu_arrow = arrow;
    }

    /// いまいる行が見えるところまで欄を送る（v3.5.1。キーボードで動いたとき。巻き上げない欄では何も起きない）
    fn reveal_row(&self, items: &[Item], sub: bool, index: usize) -> Task<Message> {
        let Some(open) = self.open_menu else {
            return Task::none();
        };
        let main = self.menu_main(open);
        let room = self.window_height - self.menu_origin(open, &main).1 - EDGE;
        let height = fit_height(items, room);
        if height >= panel_height(items) {
            return Task::none();
        }
        let view = viewport(height);
        let scrolled = if sub {
            self.menu_scroll.1
        } else {
            self.menu_scroll.0
        };
        let top = row_top(items, index);
        let bottom = top + items.get(index).map(height_of).unwrap_or(0.0);
        let to = if top < scrolled {
            top
        } else if bottom > scrolled + view {
            bottom - view
        } else {
            return Task::none();
        };
        iced::widget::operation::scroll_to(
            scroll_id(sub),
            iced::widget::operation::AbsoluteOffset {
                x: None,
                y: Some(to.max(0.0)),
            },
        )
    }

    /// 行に乗った。いまいる行にし、上の階層なら**少し待ってから**下の階層を開く・閉じる
    pub(super) fn menu_hover(&mut self, sub: bool, index: usize) {
        self.menu_cursor = Some(MenuCursor { sub, index });
        if sub {
            // 下の階層に入れたら、切り替えの待ちをやめる
            self.menu_pending = None;
            return;
        }
        let Some(open) = self.open_menu else {
            return;
        };
        let main = self.menu_main(open);
        let target = main.get(index).and_then(fold_of);
        if target == self.open_submenu {
            self.menu_pending = None;
        } else {
            self.menu_pending = Some((target, Instant::now() + HOVER_DELAY));
        }
    }

    /// 下の階層を押した・割り当て文字で開いた。**いまいる行をその見出しへ**（色が前の行に残らない）
    pub(super) fn point_at_fold(&mut self, which: Submenu) {
        self.menu_pending = None;
        if let Some(open) = self.open_menu {
            let main = self.menu_main(open);
            self.menu_cursor =
                fold_index(&main, which).map(|index| MenuCursor { sub: false, index });
        }
    }

    /// 待ちの刻み。時間が来ていれば下の階層を切り替える。`▲` `▼` に乗っていれば送る（v3.5.1）
    pub(super) fn menu_tick(&mut self) -> Task<Message> {
        let scroll = match self.menu_arrow {
            Some((sub, up)) => {
                let step = row_height() * HOVER_STEP;
                self.menu_scroll_by(sub, if up { -step } else { step })
            }
            None => Task::none(),
        };
        if let Some((target, due)) = self.menu_pending {
            if Instant::now() >= due {
                if self.open_submenu != target {
                    self.menu_scroll.1 = 0.0;
                }
                self.open_submenu = target;
                self.menu_pending = None;
            }
        }
        scroll
    }

    /// メニューを開いた・閉じた（いまいる行と待ちを捨てる）
    pub(super) fn reset_menu_cursor(&mut self) {
        self.menu_cursor = None;
        self.menu_pending = None;
        self.open_submenu = None;
        self.menu_scroll = (0.0, 0.0);
        self.menu_arrow = None;
    }

    /// メニューを開いている間のキー
    pub(super) fn menu_key(&mut self, key: MenuKey) -> Task<Message> {
        let Some(open) = self.open_menu else {
            return Task::none();
        };
        let main = self.menu_main(open);
        let sub = self.menu_sub(&main);
        let in_sub = self.menu_cursor.is_some_and(|cursor| cursor.sub) && sub.is_some();
        let index = self.menu_cursor.map(|cursor| cursor.index);
        match key {
            MenuKey::Up | MenuKey::Down => {
                let items = if in_sub {
                    sub.as_ref()
                        .map(|(_, items)| items.as_slice())
                        .unwrap_or(&[])
                } else {
                    main.as_slice()
                };
                let next = step(items, index, key == MenuKey::Down);
                self.menu_cursor = next.map(|index| MenuCursor { sub: in_sub, index });
                // 窓に入りきらない欄なら、いまいる行が見えるところまで送る（v3.5.1）
                if let Some(at) = next {
                    return self.reveal_row(items, in_sub, at);
                }
            }
            MenuKey::Right => {
                if !in_sub {
                    if let Some(which) = index.and_then(|at| main.get(at)).and_then(fold_of) {
                        return self.enter_submenu(which);
                    }
                }
                // 下の階層が無ければ右のメニューへ
                self.switch_menu(open, true);
            }
            MenuKey::Left => {
                if in_sub {
                    let back = sub.map(|(at, _)| at);
                    self.open_submenu = None;
                    self.menu_cursor = back.map(|index| MenuCursor { sub: false, index });
                } else {
                    self.switch_menu(open, false);
                }
            }
            MenuKey::Enter => {
                let item = if in_sub {
                    sub.and_then(|(_, items)| index.and_then(|at| items.get(at).cloned()))
                } else {
                    index.and_then(|at| main.get(at).cloned())
                };
                match item {
                    Some(Item::Fold { enabled: true, .. }) => {
                        if let Some(which) = item.as_ref().and_then(fold_of) {
                            return self.enter_submenu(which);
                        }
                    }
                    Some(Item::Action {
                        message,
                        enabled: true,
                        ..
                    }) => {
                        self.open_menu = None;
                        self.reset_menu_cursor();
                        return self.update(message);
                    }
                    _ => {}
                }
            }
            MenuKey::Escape => {
                // **1 段戻る**。下の階層を開いていれば閉じ、上の階層ならメニューを閉じる
                if let Some((at, _)) = sub {
                    self.open_submenu = None;
                    self.menu_cursor = Some(MenuCursor {
                        sub: false,
                        index: at,
                    });
                } else {
                    self.open_menu = None;
                    self.reset_menu_cursor();
                }
            }
        }
        Task::none()
    }

    /// 下の階層を開き、その中の最初の押せる行へ入る
    pub(super) fn enter_submenu(&mut self, which: Submenu) -> Task<Message> {
        self.open_submenu = Some(which);
        self.menu_pending = None;
        self.menu_scroll.1 = 0.0;
        let items = unindent(menu::submenu_items(which, self.menu_context()));
        self.menu_cursor = step(&items, None, true).map(|index| MenuCursor { sub: true, index });
        Task::none()
    }

    /// 隣のメニューへ（`forward` なら右）。**右クリックのメニューには隣が無い**ので動かない
    fn switch_menu(&mut self, from: Menu, forward: bool) {
        if from.is_context() {
            return;
        }
        let all = Menu::ALL;
        let at = all.iter().position(|heading| *heading == from).unwrap_or(0);
        let next = if forward {
            (at + 1) % all.len()
        } else {
            (at + all.len() - 1) % all.len()
        };
        self.open_menu = Some(all[next]);
        self.reset_menu_cursor();
    }
}

/// 巻き上げの `▲` `▼` の行（v3.5.1）。`active` が偽なら端に来ている（薄く出し、押せない）
fn scroll_arrow(sub: bool, up: bool, active: bool) -> Element<'static, Message> {
    let mark = text(if up { "▲" } else { "▼" }).size(9);
    let mark = if active {
        mark
    } else {
        mark.style(|theme: &iced::Theme| text::Style {
            color: Some(iced::Color {
                a: 0.3,
                ..theme.palette().text
            }),
        })
    };
    let b = button(container(mark).center_x(Length::Fill))
        .padding(0)
        .width(Length::Fill)
        .height(Length::Fixed(ARROW))
        .style(button::text)
        .on_press_maybe(active.then_some(Message::MenuArrowPress { sub, up }));
    mouse_area(b)
        .on_enter(Message::MenuArrowHover(Some((sub, up))))
        .on_exit(Message::MenuArrowHover(None))
        .into()
}

/// 行 1 つ（高さは決め打ち。いまいる行は色を付ける）
fn menu_row(item: Item, highlighted: bool) -> Element<'static, Message> {
    let style = if highlighted {
        button::secondary
    } else {
        button::text
    };
    match item {
        // **区切りは線で引く。** 空行だと、詰まって見えるだけで境目にならない
        Item::Separator => container(iced::widget::rule::horizontal(1))
            .padding([4, 0])
            .height(Length::Fixed(SEPARATOR))
            .into(),
        // **押せない見出し。** 並びが何のためのものかを示す
        Item::Heading(label) => container(text(label).size(11))
            .padding([6, 8])
            .height(Length::Fixed(HEADING))
            .into(),
        // 下の階層を持つ行。**右に ▸**（横へ開くことを示す）
        Item::Fold {
            label,
            accel,
            message,
            enabled,
            access,
            ..
        } => {
            // 頭は押せる行と同じだけ空ける（印 `● ` の分。名前の頭を揃える）
            let line = row![
                access_label(&format!("   {label}"), access, 13.0),
                iced::widget::Space::new().width(Length::Fill),
                text(accel).size(11),
                text("▸").size(11),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center);
            let mut b = button(line)
                .padding([4, 8])
                .width(Length::Fill)
                .height(Length::Fixed(row_height()))
                .style(style);
            if enabled {
                b = b.on_press(message);
            }
            b.into()
        }
        Item::Action {
            label,
            accel,
            message,
            enabled,
            checked,
            access,
            tooltip,
            ..
        } => {
            let head = if checked { "● " } else { "   " };
            let line = row![
                access_label(&format!("{head}{label}"), access, 13.0),
                iced::widget::Space::new().width(Length::Fill),
                text(accel).size(11),
            ]
            .align_y(iced::Alignment::Center);
            let mut b = button(line)
                .padding([4, 8])
                .width(Length::Fill)
                .height(Length::Fixed(row_height()))
                .style(style);
            if enabled {
                b = b.on_press(message);
            }
            // 乗ったら説明を出す（v3.5.1。最近使ったファイルのフルパス）
            match tooltip {
                Some(tip) => iced::widget::tooltip(
                    b,
                    container(text(tip).size(11))
                        .padding([3, 6])
                        .style(container::bordered_box),
                    iced::widget::tooltip::Position::Bottom,
                )
                .into(),
                None => b.into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 窓に入りきらない欄は縮め、下の階層の欄は窓の下端からはみ出さないよう上へずらす（v3.5.1）
    #[test]
    fn tall_panels_fit_the_window() {
        let items: Vec<Item> = (0..60).map(|_| Item::Separator).collect();
        let full = panel_height(&items);
        assert!(fit_height(&items, 200.0) < full);
        assert_eq!(fit_height(&items, 200.0), 200.0);
        assert_eq!(fit_height(&items, full + 50.0), full);
        // 見出しの行に揃えるが、下端を超えるなら上へ
        assert_eq!(sub_top(40.0, 100.0, 500.0), 40.0);
        assert_eq!(sub_top(450.0, 100.0, 500.0), 400.0);
        // 窓より高い欄は上端に付ける
        assert_eq!(sub_top(450.0, 600.0, 500.0), 0.0);
        assert_eq!(row_top(&items, 2), (SEPARATOR + SPACING) * 2.0);
    }

    fn app() -> App {
        let mut app = App::new().0;
        app.settings = crate::io::settings::Settings::default();
        app
    }

    /// 入りきらない欄は `▲` `▼` で送れる。乗っている間は刻みごとに送り、端で止まる（v3.5.1）
    #[test]
    fn the_arrows_scroll_a_tall_panel() {
        let mut app = app();
        app.window_height = 200.0;
        let _ = app.update(Message::OpenMenu(Menu::Edit));
        let (items, height) = app.menu_panel_size(false).unwrap();
        assert!(
            height < panel_height(&items),
            "ウィンドウを低くしたのに入りきる"
        );
        let max = max_scroll(&items, height);
        let _ = app.update(Message::MenuArrowPress {
            sub: false,
            up: false,
        });
        assert!(app.menu_scroll.0 > 0.0);
        // 乗っている間は送り続け、下端で止まる
        let _ = app.update(Message::MenuArrowHover(Some((false, false))));
        for _ in 0..500 {
            let _ = app.update(Message::MenuTick);
        }
        assert_eq!(app.menu_scroll.0, max);
        let _ = app.update(Message::MenuArrowHover(None));
        let _ = app.update(Message::MenuTick);
        assert_eq!(app.menu_scroll.0, max, "離れたのに送った");
        // 上へ戻すと上端で止まる
        for _ in 0..100 {
            let _ = app.update(Message::MenuArrowPress {
                sub: false,
                up: true,
            });
        }
        assert_eq!(app.menu_scroll.0, 0.0);
        // 入りきる欄では何もしない
        app.window_height = 4000.0;
        let _ = app.update(Message::MenuArrowPress {
            sub: false,
            up: false,
        });
        assert_eq!(app.menu_scroll.0, 0.0);
    }

    /// `→` で下の階層に入り、`Esc` で 1 段戻り、もう一度で閉じる。`Enter` で押す
    #[test]
    fn the_keyboard_walks_the_levels() {
        let mut app = app();
        let _ = app.update(Message::OpenMenu(Menu::File));
        // 「開く ▸」まで下へ
        for _ in 0..3 {
            let _ = app.update(Message::MenuKey(MenuKey::Down));
        }
        let main = app.menu_main(Menu::File);
        let at = app.menu_cursor.unwrap().index;
        assert_eq!(fold_of(&main[at]), Some(Submenu::Open), "{:?}", main[at]);
        let _ = app.update(Message::MenuKey(MenuKey::Right));
        assert_eq!(app.open_submenu, Some(Submenu::Open));
        assert!(app.menu_cursor.unwrap().sub);
        let _ = app.update(Message::MenuKey(MenuKey::Escape));
        assert_eq!(app.open_submenu, None, "1 段戻らない");
        assert_eq!(app.open_menu, Some(Menu::File));
        let _ = app.update(Message::MenuKey(MenuKey::Escape));
        assert_eq!(app.open_menu, None);
        // ← → で隣のメニューへ
        let _ = app.update(Message::OpenMenu(Menu::File));
        let _ = app.update(Message::MenuKey(MenuKey::Right));
        assert_eq!(app.open_menu, Some(Menu::Edit));
        let _ = app.update(Message::MenuKey(MenuKey::Left));
        assert_eq!(app.open_menu, Some(Menu::File));
    }

    /// 右クリックのメニューは押した所から開き、窓からはみ出すなら左・上へ開く
    #[test]
    fn the_context_menu_stays_inside_the_window() {
        let window = iced::Size::new(1000.0, 700.0);
        let panel = iced::Size::new(240.0, 300.0);
        assert_eq!(
            context_origin(iced::Point::new(100.0, 50.0), panel, window),
            (100.0, 50.0)
        );
        // 右下の隅で押した
        assert_eq!(
            context_origin(iced::Point::new(900.0, 600.0), panel, window),
            (660.0, 300.0)
        );
        // どちらへ開いても入らない（窓が低い）。下の端に付ける
        let low = iced::Size::new(1000.0, 320.0);
        assert_eq!(
            context_origin(iced::Point::new(100.0, 200.0), panel, low),
            (100.0, 16.0)
        );
    }

    /// 右クリックで開き、↑↓・Enter で押せる。←→ でメニューバーのほうへ移らない。外を押したら閉じる
    #[test]
    fn the_context_menu_opens_where_pressed() {
        let mut app = app();
        let at = iced::Point::new(120.0, 240.0);
        let _ = app.update(Message::OpenContextMenu {
            menu: Menu::EditorContext,
            at,
        });
        assert_eq!(app.open_menu, Some(Menu::EditorContext));
        assert_eq!(app.context_at, at);
        let _ = app.update(Message::MenuKey(MenuKey::Right));
        let _ = app.update(Message::MenuKey(MenuKey::Left));
        assert_eq!(app.open_menu, Some(Menu::EditorContext), "隣へ移った");
        // 「すべて選択」まで下へ動いて押す
        let main = app.menu_main(Menu::EditorContext);
        let target = main
            .iter()
            .position(|item| matches!(item, Item::Action { label, .. } if label == "すべて選択"))
            .expect("すべて選択が無い");
        app.menu_cursor = Some(MenuCursor {
            sub: false,
            index: target,
        });
        let _ = app.update(Message::MenuKey(MenuKey::Enter));
        assert_eq!(app.open_menu, None, "押したのに閉じない");
        // 外を押したら閉じる。メニューバーのメニューはこれでは閉じない
        let _ = app.update(Message::OpenContextMenu {
            menu: Menu::PreviewContext,
            at,
        });
        let _ = app.update(Message::DismissContextMenu);
        assert_eq!(app.open_menu, None);
        let _ = app.update(Message::OpenMenu(Menu::File));
        let _ = app.update(Message::DismissContextMenu);
        assert_eq!(app.open_menu, Some(Menu::File));
        // メニューバーのメニューは、外の押下（`DismissMenu`）で閉じる（v4.1.0 R-16）
        let _ = app.update(Message::DismissMenu);
        assert_eq!(app.open_menu, None);
        // 右クリックのメニューも閉じる
        let _ = app.update(Message::OpenContextMenu {
            menu: Menu::PreviewContext,
            at,
        });
        let _ = app.update(Message::DismissMenu);
        assert_eq!(app.open_menu, None);
    }

    /// 編集画面で右クリック: 選んだ範囲の外ならキャレットを動かし、中なら選んだままにする
    #[test]
    fn a_right_click_keeps_the_selection_it_lands_in() {
        use crate::render::Action;
        let mut app = app();
        app.document = crate::document::Document::from_text("hello world\nsecond\n".to_owned());
        let at = iced::Point::new(10.0, 10.0);
        // 「hello」を選ぶ
        let _ = app.update(Message::Editor(Action::SelectWord { line: 0, column: 1 }));
        let selected = app.selected();
        assert_eq!(selected, Some(0..5));
        let _ = app.update(Message::Editor(Action::ContextMenu {
            line: 0,
            column: 3,
            at,
        }));
        assert_eq!(app.selected(), selected, "範囲の中で選択が解けた");
        assert_eq!(app.open_menu, Some(Menu::EditorContext));
        // 範囲の外。キャレットはそこへ、選択は解く
        let _ = app.update(Message::Editor(Action::ContextMenu {
            line: 1,
            column: 2,
            at,
        }));
        assert_eq!(app.selected(), None);
        assert_eq!((app.editor.cursor_line, app.editor.cursor_column), (1, 2));
        assert_eq!(app.open_menu, Some(Menu::EditorContext));
    }

    /// 乗ってもすぐには開かず、待つと開く。下の階層に入れたら切り替えない
    #[test]
    fn hovering_waits_before_switching() {
        let mut app = app();
        let _ = app.update(Message::OpenMenu(Menu::File));
        let main = app.menu_main(Menu::File);
        let open = fold_index(&main, Submenu::Open).unwrap();
        let _ = app.update(Message::MenuHover {
            sub: false,
            index: open,
        });
        assert_eq!(app.open_submenu, None, "すぐ開いた");
        app.menu_pending = app.menu_pending.map(|(target, _)| (target, Instant::now()));
        let _ = app.update(Message::MenuTick);
        assert_eq!(app.open_submenu, Some(Submenu::Open));
        // ほかの行へ動いても、下の階層に入れば閉じない
        let _ = app.update(Message::MenuHover {
            sub: false,
            index: 0,
        });
        let _ = app.update(Message::MenuHover {
            sub: true,
            index: 0,
        });
        app.menu_pending = None;
        let _ = app.update(Message::MenuTick);
        assert_eq!(app.open_submenu, Some(Submenu::Open));
    }
}
