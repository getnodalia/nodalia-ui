# Nodui: patches on egui 0.37.0

Base: upstream tag `0.37.0` (`841a328b`). The table lists each patch, who wrote it and where it stands
upstream. The commit ids are those of the full history, which this repository does not carry (it starts
from a snapshot): they are in [getnodalia/foundation](https://github.com/getnodalia/foundation),
branches `vendor/egui/*`. `NOTICE` credits every author.

Apps patch every egui-family crate they use to one commit of this repository, so only one egui
resolves. The window layer, `winit`, is in this repository too: `winit/PATCHES.md`. Drop a patch when an egui release in use contains it.

E1 to E23 were written for an earlier family of apps, before Nodalia maintained this engine. Test
runs named below (`scroll-review-03`, `audit34`...) are the original authors' records: Nodalia has not
repeated them unless `NODALIA.md` says so.

E25 to E34 come from the copy of egui that Torno kept in its own repository. They were written for the
CAD app Torno's code began as (SolidCraft), over the same egui 0.37.0.

| # | Commit | Crate | Change | Upstream | Why | Author |
|---|---|---|---|---|---|---|
| C25 | (this repository) | nodui-kit-egui | a control that takes the whole host goes by the id of the host in the accessibility tree | original Nodui component | a program that names a control by its response named the group around it, and a screen reader read a group with one thing in it | Nodalia |
| C26 | (this repository) | nodui-kit-core | a selection set together with another text is for that text, and is no longer moved as if it were for the old one | original Nodui component | a program that replaced a value and selected all of it left the last character out, so what was typed next did not replace it | Nodalia |
| C27 | (this repository) | nodui-kit-egui | what has the keyboard keeps it while the window is in the background | original Nodui component | the caret and the selection of a field were lost between two inputs sent to a window without focus | Nodalia |
| C28 | (this repository) | nodui-kit-core | a number field shows a unit, takes a format and a way to read of its own, tells what is being written, and rounds a drag to what its speed changes | original Nodui component | an app with sums, timecodes or units in its numbers could not use it | Nodalia |
| C29 | (this repository) | nodui-kit-core | a press after asking for the natural height finds things at the size they are shown | original Nodui component | below its text, a field higher than it did not take a click | Nodalia |
| C30 | (this repository) | nodui-kit-core | a number that is being written is as large for a screen reader as the field it is in | original Nodui component | it lost its name and its place in the tree of the app while it was written | Nodalia |
| C31 | (this repository) | nodui-kit-egui | an arrow that a control does nothing with moves the keyboard the way it points, as from a control of egui's | original Nodui component | the arrows stopped at a button of Nodui, so a menu with them could not be walked | Nodalia |
| C32 | (this repository) | nodui-kit-core | a number field can count what is written only at the end (Escape forgets it), be dragged only to the sides and at other paces, be aligned and light its text under the pointer | original Nodui component | the figures of Toma's properties and its timecodes work that way | Nodalia |
| C33 | (this repository) | nodui-kit-egui | a control hears Escape before egui takes the keyboard from it | original Nodui component | Escape in a number that counts at the end kept what was written | Nodalia |
| C34 | (this repository) | nodui-kit-core | a number field draws another text that is as wide as the one before | original Nodui component | A number set from outside went on showing the old one when both were as wide | Nodalia |
| C35 | (this repository) | nodui-kit-core | the wheel and the fingers over a scroll bar move what it scrolls | original Nodui component | beside a list they did nothing there | Nodalia |
| C36 | (this repository) | nodui-kit-core, nodui-kit-egui | `Pane`: a part of an egui window that scrolls up and down, from side to side or both, with the inertia, the bounce and the bar of the core; `Scroll::event` and `Scroll::shown` are public | original Nodui component | a panel can leave `egui::ScrollArea` before its contents leave egui | Nodalia |
| C37 | (this repository) | nodui-kit-core | `scroll_bar_across` and `Scroll::event_across`: a bar for the bottom, and what scrolls from side to side hears the wheel and the fingers | original Nodui component | only the table could scroll that way, and without a bar | Nodalia |
| C38 | (this repository) | nodui-kit-egui | `Pane` takes what goes past its place by less than a step of egui's rounding as fitting in it | original Nodui component | contents as large as a place cut between two steps showed both bars with nothing to scroll to | Nodalia |
| C43 | (this repository) | nodui-kit-egui, nodui-controls | `Host::{keep_tab, keep_arrows}`; a host takes the keys of the pass in which the app gave it the keyboard, and Tab passes by one where nothing can have it; `Slider::keyboard`, `Capsule::for_the_pointer`; a host in a place that could not be used has the keyboard as soon as it can; a pane tells its bars to a screen reader and can have none; controls: `Area::{rows, follows, no_bar, marked, max_width}`, `Scrolled::content_size`, `Dialog::aside` and a title in up to three lines, `Button::{before, ticked}`, `Controls::menu_of`, `Field::{read_only, keeps_tab}`, `Number::{at_the_end, lenient}`, what is kept of a control is of its window, numbers and sliders that tell a screen reader their value and its limits | original Nodui component | what the panels of Ánima and Pulso need and Toma's did not | Nodalia |
| C42 | (this repository) | nodui-controls | new crate: buttons, check boxes, fields, numbers, lists, menus, sliders, dials, colours, dialogs and places that scroll, on the core and shown in egui panels | original Nodui component | every app had to write the glue between its panels and the core; this is Toma's, made general | Nodalia |
| C41 | (this repository) | nodui-kit-core | the hint of a field of many lines wraps | original Nodui component | a long hint was cut at the width of the field | Nodalia |
| C40 | (this repository) | nodui-kit-core | `Pad`: a surface whose knob moves both ways at once, over whatever is drawn under it | original Nodui component | the saturation and the lightness of a colour are chosen together, and there was no colour picker | Nodalia |
| C39 | (this repository) | nodui-kit-core | `Slider` upright, as a dial, `relative` and on a `scale` of its own; a tenth as fast with Ctrl or Cmd | original Nodui component | the faders and the pan dials of a mixer | Nodalia |
| C24 | (this repository) | nodui-kit-core | the accessibility tree leaves out a text that only repeats the name of what it is in | original Nodui component | a screen reader read the name of each button twice | Nodalia |
| C23 | (this repository) | nodui-kit-core, nodui-kit-egui | `Ui::set_usable`: a host in a disabled part of a window is disabled too, and faded once | original Nodui component | a control of the kit's own among egui's has to stop with them | Nodalia |
| C22 | (this repository) | nodui-kit-egui | a host given less than no room shows nothing | original Nodui component | a squeezed panel comes out smaller than its margins, and the engine stops the app on a negative size in debug builds | Nodalia |
| C21 | (this repository) | nodui-kit-core, nodui-kit-egui | `view::item`: a thing that is chosen, opened, carried away and has a menu | original Nodui component | media panels need clicks with their modifiers and count, drags and menus from one place | Nodalia |
| C20 | (this repository) | nodui-kit-core, nodui-kit-egui | `Slider` with a centre, a coloured track, a reset and a way back; `tiles`, `proportion`, `leave_keyboard`; bitmaps compared by identity | original Nodui component | editors have sliders that start at zero and grids of pictures, and their transport keys stay theirs | Nodalia |
| C19 | (this repository) | nodui-kit-core | `PressState::marked`: the keyboard is there and did not come with the pointer | original Nodui component | a clicked button must not stay highlighted | Nodalia |
| C18 | (this repository) | nodui-kit-core | a button that says whether it is on | original Nodui component | screen readers hear the current choice of a row of buttons | Nodalia |
| C17 | (this repository) | nodui-kit-core, nodui-kit-egui | ask an interface how tall it wants to be at a width | original Nodui component | a host can give a scrolled or popped-up interface the height it needs | Nodalia |
| C16 | (this repository) | nodui-kit-core, nodui-kit-egui | share paragraph selection and sparse visual row lookup | original Nodui component | select CRLF as a unit and skip previously traversed rows | Nodalia |
| C15 | (this repository) | nodui-kit-core, nodui-kit-egui | share a lazy UTF-8 scalar index across fixed layouts and the host | original Nodui component | avoid a table for ASCII and visit only selected rows | Nodalia |
| C14 | (this repository) | nodui-kit-egui | detect focus loss from the raw window state when there is no focus event | original Nodui component | cancel a stale release while preserving new clicks on panels without keyboard focus | Nodalia |
| C13 | (this repository) | nodui-kit-core, nodui-kit-egui | bind pointer capture to its initiating button and cancel it on window focus loss | original Nodui component | prevent a late release from activating a control after switching windows | Nodalia |
| C12 | (this repository) | nodui-kit-core | resolve initial input and recheck directed actions after a viewport change | original Nodui component | accept the first click and reject stale virtual rows before paint | Nodalia |
| C11 | (this repository) | nodui-kit-core, nodui-kit-egui | resolve display changes before dispatching input | original Nodui component | keep pointer and semantic targets aligned with the new layout during resize and scale changes | Nodalia |
| C10 | (this repository) | nodui-kit-core, nodui-kit-egui | expose virtual outlines and their actions through AccessKit | original Nodui component | name and navigate mounted tree items while keeping one tree tab stop | Nodalia |
| C9 | (this repository) | nodui-kit-core | reveal a source row and fold or expand whole subtrees | original Nodui component | follow search results and keep selection and scroll anchors across a single rebuild | Nodalia |
| C8 | (this repository) | nodui-kit-core | add sparse expandable outlines to the virtual list | original Nodui component | keep row identity, parent selection and scroll position across folds | Nodalia |
| C7 | (this repository) | nodui-kit-core | scroll a range under a captured pointer at the edges | original Nodui component | extend a selection beyond the viewport and stop work on release | Nodalia |
| C6 | (this repository) | nodui-kit-core | opt in to reactive rectangular selection on virtual tables | original Nodui component | keep the anchor across row eviction and let a touch pan cancel a pending tap | Nodalia |
| C5 | (this repository) | nodui-kit-core | virtualize fixed headings and a corner around a table | original Nodui component | keep row and column labels in sight while scrolling | Nodalia |
| C4 | (this repository) | nodui-kit-core | opt in to starting horizontal touch pans in a grid | original Nodui component | cancel the pending cell tap and keep vertical gestures intact | Nodalia |
| C3 | (this repository) | nodui-kit-core | virtualize both axes of a table with sparse measurements | original Nodui component | keep the mounted cells bounded on large sheets | Nodalia |
| C2 | (this repository) | nodui-kit-core | measure rows at their actual width and anchor scrolling | original Nodui component | keep the same text in view while rows wrap | Nodalia |
| C1 | (this repository) | nodui-kit-core | sparse height index and variable list with keyboard navigation | original Nodui component | keep rows of different heights virtualized | Nodalia |
| E1 | `8f3abf06` | eframe | `NativeOptions::viewport_hooks` (`ViewportHooks`): each viewport's native window on create/remove, and every viewport's raw input before egui (immediate viewports included); honoured by `run_native` and `create_native` | not proposed upstream yet | native Wayland pen input | skylartaylor |
| E2+E3 | `9dd799ab` | egui-wgpu | fit a surface within `max_texture_dimension_2d`; first configure and renderer creation inside wgpu error scopes, returned as `WgpuError::ConfigureSurface` / `CreateRenderer` | not proposed; the surface fit would close emilk/egui#8361 | crash reports from a PDF editor and a spreadsheet | aiongg, jcl-bit, aAffliu |
| E4 | `66bacf23` | egui-winit | Wayland: copy and paste through winit's clipboard (`winit::platform::wayland::Clipboard`, W15), so smithay-clipboard doesn't bind a second data device; PRIMARY goes through arboard meanwhile | emilk/egui#8657 (draft) | clipboard reports on Hyprland; ported from the 0.36.2 patch `c01acc2`; needs winit W15 | Carmine Paolino |
| E5 | `0e27d87e`, `777977b7`, `f7e89e23`, `5b2b8e19` | epaint, egui | bidi text: right-to-left runs shaped, rows in visual order, marks, end caret and selection; word-motion underflow fix; tests build without `default_fonts` | emilk/egui#8577 (open) ported, with #8698 and review fixes | language support | aiongg, Abdu Benayad, odessadraekavik, Carmine Paolino |
| E6 | `0abfabcf` | egui | `request_focus` on the focused widget no longer interrupts IME composition | not proposed | IME input | aiongg |
| E7 | `0670c58a` | egui-winit | Windows: letter keys from the virtual-key code on layouts without A–Z (Russian, Arabic, Hebrew) | not proposed | shortcuts on non-Latin layouts | aiongg |
| E8 | `1b03c10f` | egui | `TextEdit` no longer clips glyphs above or below the row (Thai, Vietnamese, Arabic marks) | not proposed | language support | aiongg |
| E9 | `b2f5cafc`, `e1341a3d`, `5105330d`, `75a5b3d3` | egui | `Style::right_to_left` mirrors menus, scroll bars, headers, title bars, combo boxes, checkboxes, popups, resize grips | not proposed | RTL UI | aiongg |
| E10 | `dc90c13e`, `c8e573f7`, `34b2c0d4` | eframe (web) | named keys not typed as text; letter keys from `KeyboardEvent.code` on non-Latin layouts; `lang` on the hidden input and speech | not proposed | web builds | aiongg |
| E11 | `92e61afd` | epaint | glyphs rasterized on a single-threaded vello_cpu context, so its `multithreading` feature no longer panics | emilk/egui#8641 (open draft, flush only) | servo and a vector editor enable `multithreading` | aiongg |
| E12 | `e955bb18`, `485c0b89`, `0185887c`, `7015ac23`, `4067b2c4`, `620e070e` | epaint, egui | `LayoutJob::direction`; RTL paragraphs right-aligned; `…` at the visual end; UAX #9 rule L1; linear-time reordering in which isolate initiators, PDI and marks like RLM keep their own levels (on E5) | not proposed; follow-up to #8577 | language support | aiongg, Abdu Benayad |
| E13 | `5e4da7f4` | epaint, egui | caret, hit-test, Delete and Backspace by grapheme cluster (on E5) | not proposed | language support | aiongg |
| E14 | `cbd77549`, `b3722ac0` | epaint, egui | `FontTweak::fallback_align`: fallback fonts on the primary baseline, rows grow to fit; default unchanged | not proposed | CJK and Indic fallback fonts | aiongg |
| E15 | `f1cae609` | epaint, egui | `LineBreaker` trait (`SimpleLineBreaker` keeps the old rules), grapheme-safe emergency breaks, `LayoutJob::language` | not proposed | an app's own line-breaking rules | aiongg |
| E16 | `b3ef9771`, `bed6dfe3` | epaint, egui | visual cursor movement with affinity, Home/End in reading order, password mask per cluster, neutral paragraphs inherit direction | not proposed | language support | aiongg |
| E17 | `520435df` | egui | `Context::set_language`, `UiBuilder::language`, `Response::accessible_language`; AccessKit root language; one text run per bidi level | not proposed | screen readers | aiongg |
| E18 | `89de8f3c` | eframe | `Frame::set_ui_language` sets `Context::set_language`; web falls back to `Context::language` | fork-only | the app's UI language | aiongg |
| E19 | `d64047bf`, `642b74f7`, `baeb4515` | egui-winit, egui | one letter-key rule for Windows, macOS and Linux (first Latin group); `RawInput::keyboard_layout_is_latin`; `RawInput::latin_layout_chars` (each key's Latin layout character, so a key without a Latin letter is no letter shortcut) | fork-only until winit has the APIs | shortcuts on non-Latin layouts; needs the patched winit | aiongg |
| E20 | `23955535` | egui | widget text laid out in the language of its `Ui` | fork-only (goes with E15 and E17) | language support | aiongg |
| E21 | `a70470b0` | egui-winit, egui | `ImeEvent::DeleteSurroundingBytes`: `TextEdit` deletes the exact bytes an input method replaces, in the commit's undo step | not proposed | macOS press-and-hold and dictation, Wayland input methods; needs the patched winit | aiongg |
| E22 | `0afe145e` | egui_extras | fallback highlighter: JavaScript without TypeScript's keywords (`type`, `readonly`, `namespace`, `keyof`, `declare`, `abstract`); TypeScript unchanged | emilk/egui#8851 (draft) | a PDF editor's JavaScript editors | Aleksander Helgaker |
| E23 | `7f849e50` | egui | dragging a `Resize` corner keeps a direction that isn't resizable, with the corner on either side (on E9) | emilk/egui#8852 (draft); same bug as emilk/egui#7047 | a PDF editor's script box | Aleksander Helgaker |
| E24 | `64cb31c0`, `d737b0f9` | egui | a subtler rubber band on scroll areas: the stretch is cut to 7% of the viewport for a trackpad and 15% for touch, with a gentler follow slope | fork-only (upstream keeps these as constants) | Nodalia's scroll feel | Nodalia |
| E25 | (this repository) | egui | `KineticScrollStyle::large_stretch` (off by default) gives upstream's rubber band back, for an app that offers the choice | fork-only | a CAD app's scrolling preference | SolidCraft contributors |
| E26 | (this repository) | egui, eframe | `RawInput::repaint_on_pointer_move` (default true), `App::repaint_on_window_event`, `App::repaint_on_device_event` (root viewport only): a native app can take an event without painting | emilk/egui#8768 (open), backported | a 3D view that skips frames for pointer motion that changes nothing | emilk/egui#8768, backported by SolidCraft contributors |
| E27 | (this repository) | egui | `Context::widget_hits_at(pos)`, the hit test the next pass would start with; `WidgetHits` is exported | not proposed | goes with E26 | SolidCraft contributors |
| E28 | (this repository) | egui-winit | with no button held, queued pointer motion joins the motion at the end of the queue | not proposed | goes with E26: skipped frames don't pile up events | SolidCraft contributors |
| E29 | (this repository) | egui-wgpu | a surface configure the device refuses is retried with a growing delay (16 ms to 1 s) and the surface recreated every 3 refusals. For the main window's first configure the error still goes to eframe (E3), so the app can fall back. `WgpuError::ConfigureSurface` now carries a `ConfigureError` | not proposed | D3D12 "Failed to wait for GPU to come idle" closed the app | SolidCraft contributors |
| E30 | (this repository) | egui-wgpu | a lost device is found by a probe before each frame's uploads (`DeviceLost`, `RenderState::device_lost`); the painter then draws nothing instead of panicking, and an acquired frame always gives its image back (`AcquiredFrame`) | not proposed | driver resets closed the app | SolidCraft contributors |
| E31 | (this repository) | egui-wgpu | the drawable is acquired before paint callbacks are prepared | not proposed | a skipped frame left cached GPU resources uninitialised | SolidCraft contributors |
| E32 | (this repository) | egui-wgpu | MSAA is limited to what the device supports, and is 1x on OpenGL (`RenderState::msaa_samples`, `msaa_supported`); the default device asks for the adapter's format features and largest 2D texture | not proposed | a saved 8x closed the app at start; black frames on Mesa | SolidCraft contributors |
| E33 | (this repository) | egui-wgpu | a window other than the main one presents without waiting for vsync where it can | not proposed | two waits per frame halved the frame rate | SolidCraft contributors |
| E34 | (this repository) | egui-wgpu | `set_startup_hook` reports each step of bringing the GPU up; a frame compositor hook on the renderer; a refused staging buffer skips the frame; an adapter selector may defer to the normal request by returning `Err(USE_DEFAULT_ADAPTER)`, so its type stays upstream's | not proposed | crash reports that say which driver step failed | SolidCraft contributors |
| E35 | (this repository) | egui, egui-winit | pens: `Event::Pen` (which end, contact, pressure, tilt, rotation, barrel button) from winit's W32, `InputState::pen`, and `InputState::pointer_path`: every report of the pointer since the last pass with the pressure of its moment, and `InputState::pointer_press_path` from the press on. The Painting demo draws with it | not proposed | drawing tablets in the Creator and Office apps, the same on every platform | Nodalia |
| E36 | (this repository) | eframe (web) | pens: every joined report of a `PointerEvent`, the eraser button, no second copy of the pen as a mouse or as a touch, and the hand that holds the pen does nothing | not proposed | the same on the web | Nodalia |
| E37 | (this repository) | egui-winit | a held mouse button counts as held for E28 without `simulate_touch_screen` too | not proposed | E28 joined the points of a drag into the last one of each frame, so strokes lost their shape | Nodalia |
| E38 | (this repository) | egui | `Context::register_accesskit_parent` is public | not proposed | accessibility nodes of an interface that is not made of egui widgets (`nodui-kit-egui`) need their place in the tree | Nodalia |
| E39 | (this repository) | egui | `Options::decimal_separator`: `DragValue`, `Slider` and `RangeSlider` show the decimal mark of the person's region and read both it and `.`; custom formatters and parsers keep working with `.` | not proposed | apps follow the system's regional format | Nodalia |
| E40 | (this repository) | epaint | a face keeps the last 16 shape plans (script, direction, language, variation) instead of making one for every run of text | not proposed | making the plan was 41 % of laying out a label; the first frame of 480 labels takes a third less | Nodalia |
| E41 | (this repository) | egui | text typed or composed in a `TextEdit` leaves the caret by what was written where the direction of the text changes, as pasting already did | not proposed | the caret jumped to the other side of a Hebrew or Arabic letter typed next to Latin ones; found comparing it with the field of `nodui-kit-core` | Nodalia |
| E42 | (this repository) | egui | a shift-click or a drag starts a new column for up and down | not proposed | they went back to the column of before the mouse moved the caret; found the same way | Nodalia |
| E43 | (this repository) | egui, egui-winit | `set_wintab_pens`: an app can ask for WinTab pens (winit W34), for tablet drivers used with Windows Ink off | not proposed | drawing tablets as Lienzo supported them, now for every app | Nodalia |
| E44 | (this repository) | epaint | separate text and emoji presentation in the face cache and prefer an installed color face for emoji | not proposed | Arco digits, hearts and signs hid color keycaps, selectors and joined sequences | Nodalia |
| E45 | (this repository) | egui | `Context::replace_scroll_target` and `take_scroll_delta`: a container that is not a `ScrollArea` can answer `scroll_to_rect` and the like | not proposed | nodui-kit-egui's `Pane` (C36) | Nodalia |

E1 changes from `e7e37ad`: the hooks are installed in `init_native`, so `create_native` uses them too, and a
unit test covers installing and replacing them. E2+E3 is the same change as `b02321d` with a `surface_fit`
test. E4 is the 0.36.2 patch `c01acc2` on 0.37's `unsafe` `Clipboard::new`; it is merged last because it
needs the patched winit pin. The local E4/P2b follow-up below replaces E4's temporary
PRIMARY gap once the reviewed winit W15P API is pinned.

## Follow-ups made during the move to 0.37

Written by skylartaylor (`173cc737`, `6d518fc7`, `8269f7c4`), with the notes as they left them; only the names of the apps they mention are now generic.

### Local E4/P2b: bounded asynchronous Wayland clipboard and PRIMARY bridge

Historical text-only boundary: the PNG integration status below supersedes its temporary
image refusal and pending-test statements.

`egui-winit` now consumes winit's reviewed W15/W15P transfer API for the Wayland event path
instead of calling the bounded-but-blocking `load_text`/`load_primary_text` compatibility
wrappers. A paste shortcut or middle-click starts `begin_load_text`/`begin_load_primary_text`
with a caller-owned `TransferHandle`; the transfer deadline and byte cap stay in winit, and the
worker only requests a repaint of the requesting viewport through `Context::request_repaint_of`.
The completion wake is not a generic `WindowEvent` broadcast and workers never inspect egui
state.

Each per-window `State` keeps the handle with its exact `ViewportId`, `WindowId`, focus owner
and input generation. The next `take_egui_input` drains a completed handle once, revalidates it
and emits `Event::Paste` or `Event::MiddleClickPaste`. A completion is dropped when the target
window was replaced or closed, the input generation moved on, a regular paste's focused widget
changed, or a middle-click's captured position resolves to a different egui layer (for example a
modal or popup). Another key press/edit, pointer press, focus loss, close or hide cancels the
handle. A wheel scroll cancels only a pending PRIMARY read. Key/pointer releases and repaints do
not cancel. A focus gain does not cancel a PRIMARY read from the same generation: a click-to-focus
compositor may dispatch the middle-click press before `wl_keyboard.enter`, so that `Focused(true)`
is part of the click. If winit rejects the PRIMARY read because the active seat has not focused
the window yet, the bridge keeps one deferred request and retries it when `Focused(true)` arrives.
A middle-click paste tolerates at most that one focus move; later focus churn is stale. This
preserves the old synchronous path's independence from keyboard focus without allowing a modal
opened later to receive the paste.

`PRIMARY` ownership claims and regular clipboard copy claims stay synchronous. `State` captures
winit's `InputOriginToken` while handling the triggering key press or pointer press/release and
consumes it for the next matching claim in the same generation, rather than reading the latest
serial at platform-output time. Programmatic output without a captured token falls back to winit's
latest fresh input origin; that provenance is approximate and documented here. A rejected claim
is logged at `warn` (instead of `debug`), counted by `State::clipboard_failure_count()`, leaves the
previous selection in place and is not retried. Winit permits one claim per selection family per
input turn, so a second same-pass `CopyText`/selection claim fails visibly under that contract.
`ViewportCommand::RequestPaste`, `RequestCopy` and `RequestCut` are routed through
`State::request_paste`, `request_copy` and `request_cut`; eframe no longer calls the blocking
`clipboard_text()`/`clipboard_image()` compatibility methods for those actions.

A present zero-byte regular or PRIMARY text stream is a successful empty value, not an absent
offer. Wayland image fallback is deliberately disabled on the event path until winit can carry an
image offer through a validated bounded transfer: there is no synchronous arboard read and no
arbitrary first-seat fallback there. An absent or non-text regular offer (including `InvalidData`,
which winit also uses for a stale winit self-source) and an image-only clipboard therefore become
a logged, counted no-op instead of a blocking image paste. Non-Wayland synchronous paths keep
their existing image fallback, and `get_image`/`set_image` remain arboard-only compatibility APIs
outside the event path. File-drop behavior is unchanged. A winit image-transfer API (or a
bounded image probe) and a distinct "non-text offer"/"stale self-source" error kind remain the
proper upstream follow-up; this fork does not modify winit. The focus owner used for revalidation
is egui's `Context`-global `Memory::focused`, so multiple viewports share that discriminator; the
per-state viewport, target window and input generation still prevent cross-window delivery.

Headless tests in `clipboard_bridge.rs` exercise delayed regular/PRIMARY completion and wake,
two independent targets, edit-generation/focus staleness, close and target replacement,
release/repaint non-cancellation, present-empty versus absent versus interrupted results,
synchronous once-per-family claims, exactly-once delivery, focus-gain survival, the single
middle-click focus-move tolerance, wheel/layer invalidation, deferred PRIMARY retry and captured
claim-token provenance. The production adapter is compiled only when winit provides the reviewed
W15P bounded API. These tests have not been run after this repair, and no compositor or native
Wayland evidence is claimed here: Hyprland, KWin and Mutter still need their matrix runs after the
winit and egui integration pins exist.

- Selection actions (#8763): response inspection no longer surrenders text focus. The
  click-away policy is applied when the widget is registered, inside its existing context
  lock. With `SurrenderFocusOn::Clicks`, same-pass toolbar actions can read the prior
  selection in either widget order. `Presses` still ends focus on press; an action delayed
  until release must capture its selection at press. Delayed context-menu actions own
  the selection captured when opened. Existing keyboard Copy and right-click caret
  placement are preserved. This does not extend unfocused selection lifetime.
  `crates/egui/tests/text_edit_selection_actions.rs` exercises real pointer and keyboard
  events: the three original regressions fail before the patch while both behavior controls
  pass. Eight tests now also cover restoring focus after toolbar actions, capture on press,
  and a discarded pass. The integrated egui suite passed 148 tests with clippy clean
  before the subsequent ScrollArea expansion; completion-popup tests passed all ten cases.

### Local P7: pair shortcut releases with delivered presses

`egui-winit` now remembers the actual egui key emitted for each physical/native key. Repeats retain that identity across layout or Command changes; release clears it only after the final physical alias releases. Clipboard interception retires a prior ordinary press and records that no replacement Key-down was sent. Windows IME interception retires the exact prior identity. Focus loss and viewport destruction clear tracking. Fully unidentified keys cannot be paired reliably after layout changes, so an unidentified release conservatively clears only that ambiguous subset; identified native scan codes retain normal pairing. Text and modifier reporting still uses the current OS event.

Fresh adversarial review identified clipboard-marker upgrades and defensive Process-release handling. Both are repaired. Fifteen X11-feature tests pass in `held-review-04`, including real State press/release helpers feeding egui key-down and press-count state; clippy passes in `held-lints-05`. The pinned Windows backend filters Process presses before this layer, so that branch is defensive compatibility. Default-feature/Wayland and native Windows/macOS delivery remain unqualified.

Selection follow-up review: delayed context-menu actions must capture the range when the menu opens; egui does not preserve an unfocused TextEdit range. Immediate `request_focus` before the field is shown can still be undone by its click-away policy. Toolbar actions that restore editing must apply their focus request after all relevant widgets have been shown (for example, collect the action and restore focus at the end of the UI closure). `request_focus_next_frame` is private to egui. The pointer-event condition now short-circuits before the per-widget focus lookup on idle passes. Completion-popup tests pass all ten cases. Five alternating baseline/patched idle-pass pairs completed with identical mesh hashes, but the timing coefficient of variation (5.45%/11.24%) exceeded the 5% noise gate. Performance qualification remains open; no speedup or equivalence is claimed.

### Local ScrollArea explicit-offset repair (qualification in progress)

A document zoom can request an offset beyond the previous frame's scroll bounds while also growing the content. The 0.37 beginning-of-pass kinetic step applied those old bounds to that new position: the content was painted at the requested offset, but the saved state sprung backward, moving it on the following frame. A programmatic offset also inherited an earlier gesture's velocity/animated target.

Explicit offsets now clear the previous velocity and target on the specified axes and skip the pre-layout physics step on those axes. End-of-pass clamping uses current content bounds. Other axes retain momentum. The managed `scroll-control-01` run demonstrated two failures before the repair (1800→1787.6 and 800→816.4). `scroll-fixed-01` passed the original seven tests, and a word processor's pointer-zoom test passed in `targeted-08`. Fresh review found sticky-end and drag-release interactions; the expanded implementation clears those prior states per requested axis while preserving same-frame wheel and scroll-to actions. Sixteen ScrollArea tests and clippy pass in `scroll-review-03`. Tests drive actual drag press/move/release frames, priming the hit-test area before the press. The existing one-frame paint/state mismatch for out-of-range requests remains documented and is not claimed fixed.

### Local P7b: outgoing IME surrounding text and viewport-command ownership

`IMEOutput` now carries an IME-owning editor identity (`owner`), a per-focus
`context_generation`, the `IMEPurpose`, a bounded available/unavailable surrounding-text
payload and an `ImeChangeCause`; password contexts never publish text. `TextEdit` emits logical
committed text with UTF-8 byte cursor/anchor positions and excludes its pre-edit. `egui-winit`
delivers fresh text on Wayland through winit `text-input-v3`, using one dedicated clear for an
owner/generation/purpose boundary and preserving the composition for ordinary same-owner edits.
The bridge keeps its cache until a real platform transition or context clear; redundant external
`IMEAllowed`/unchanged `IMEPurpose` commands do not erase knowledge needed to plan
`ClearThenSet`. Focus loss and composition interruption reset the bridge cache;
`WindowEvent::Destroyed` resets that cache where present and the per-window IME
cursor/purpose/enable latches on every platform.

Immediate viewports also return their own viewport commands with the child `FullOutput`, so an
eframe immediate renderer can pre-apply `IMEAllowed` before that child publishes surrounding
text. Parent and sibling command queues are not consumed by the child.

This patch changes the public `egui_winit::process_viewport_commands` signature from the
upstream window-only form to:
`process_viewport_commands(ctx, &mut info, commands, window, &mut state, &mut actions_requested)`.
The extra `&mut State` lets `IMEAllowed` update the owning window's gate and bridge synchronously;
integrations must call it only after both the window and its `State` exist.

This was reviewed against winit revision `ae48c756a3b81125eb796c0cc6dccf60990d1181`; the workspace
now pins the later `a517b3846ee8457d84ee4975110bfda6797c44dc` (see the top of this file).


### Local IME unavailable-receipt stamps (helper layer)

`ime_context::ImeMutationStamp` now carries a private optional revision on unavailable stamps.
`unavailable_at_revision`, `unavailable_revision` and the existing `unavailable` expose the
producer contract; `from_committed` and `from_surrounding_text` never attach a revision.
Available stamps still compare exact bounded text plus selection, so their identity is unchanged.
An unavailable -> unavailable receipt needs both revisions with `before < after`; a mixed
available/unavailable transition needs a revision on its unavailable side. Missing, equal,
decreasing or one-sided revisions poison the frame and clear an earlier receipt chain.
`ImeObservation` gains a private field and `unavailable_revision(rev)` builder. Available and
password observations discard the revision; password text remains unavailable and redacted.
`ContextState::baseline` and the compressed receipt chain retain stamps rather than bare
snapshots, so a revision-only unavailable change is a changed observation without a receipt.

This is the shared helper layer only. The engine-owned transaction/outcome and the word
processor's producer adapters are separate work; no application source is changed here. Managed verification
is pending; no test result is claimed by this entry.

### Texture-delta destructor during panic unwinding

A presentation app's strict missing-glyph regression exposed a second panic in `TexturesDelta::drop`,
which aborted the test process while the original UI failure was unwinding. The local repair
keeps the debug assertion for ordinary unhandled deltas, but suppresses that second assertion
only while the thread is already panicking. It does not count deltas as rendered or weaken the
normal ownership rule. Regression tests must preserve the original panic payload and still
reject an ordinary unhandled drop. Debug/release tests and a fresh adversarial review are required.

### Local bidi cursor affinity repair (qualification in progress)

`Galley::clamp_cursor` retains the affinity of a valid character cursor. Converting through
`LayoutCursor` otherwise loses which side of a mixed-direction boundary the cursor occupies,
so TextEdit can jump or become stuck on the next arrow-key frame. Out-of-range indices retain
the prior clamping behavior. Regressions cover both affinities, wrapped rows, out-of-range
indices, visual motion with intervening clamps, and persisted TextEdit state across idle frames.
An interface design app also exercises visual rename, selection and insertion with actual Hebrew font input.
These new checks and fresh review are pending.


### Local E4/P2b: integrated PNG clipboard status — 2026-10-24

The event path now supports bounded regular PNG copy/paste through the winit-owned Wayland
transport. `clipboard-image` implies `clipboard`; the PNG-only codec uses bounded global
encode/decode workers and memory admission. A merged PlatformOutput selects the last regular
text/image command independently of PRIMARY. Claim origins belong to the prepared input batch;
stale captures fail explicitly. A newer regular winner cancels older image work before its own
admission, including failure. Accessibility copy/cut/paste enters the same State request path.

Before this documentation update, the implementation source and required untracked modules
matched the staging snapshot qualified by `clipboard-image-smoke-20261024-025844-315945`.
The bridge/codec suite passed 124 tests and strict library/test clippy in `png-probe-build-19`;
that job then failed its native-example build for missing `winit/rwh_06`. `feature-lints-26`
passed strict native-example clippy with that feature and reduced-feature checks (the latter
retain dead-code warnings). `native-final-27` built that probe and passed 25 private-Sway checks
through real State input/output, exact external/self PNG/text, malformed/absent negatives, mixed
last-wins output, worker wakes and an unchanged external PRIMARY sentinel. The probe maps and
presents a softbuffer window; it is not a full application or multi-seat acceptance test.

Other compositor/platform, slow-peer/focus-transfer, full workspace and accepted performance
gates remain open where not independently recorded. The source includes all earlier text,
selection, IME, scroll and tessellation repairs; their existing evidence is preserved separately.
The canonical immutable winit pin and lock are now aligned. Managed `canonical-lock33` and
`audit34` passed lock generation and locked/offline metadata validation; the only dependency
identity change was the qualified local winit source becoming its exact canonical Git revision.
Consumer egui-family pins and their canonical locks remain a separate landing step.
