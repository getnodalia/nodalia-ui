# Capabilities and maturity

What the own core does, against what apps get today from the derived engine. Levels:

- **0** nothing yet
- **1** exists, with tests of its own; no app uses it
- **2** used by a panel of a real app
- **3** used by several apps on more than one system
- **4** at least as good as what it replaces, with the measurements that show it

No row goes up without its evidence.

| Capability | Core | Evidence | Missing before level 2 |
|---|--:|---|---|
| Reactive state | 1 | `reactive::tests` | a bridge for work done in other threads |
| Incremental layout | 1 | `a_change_costs_the_same_in_a_small_and_in_a_large_interface` | general grid layout, wrapping rows |
| Exact repaint region | 1 | `partial_frames_are_the_same_as_whole_ones` | a renderer that uses it |
| Drawing of one's own | 1 | `what_is_painted_clipped_is_cut_and_what_follows_is_not`, `a_border_stays_inside_what_it_frames`, `a_text_can_be_turned`, `a_fill_can_go_from_one_colour_to_another`, `a_ramp_goes_through_its_colours_inside_its_rectangle`, `a_shape_of_straight_sides_can_be_filled`, `scene::tests` for dashed lines, `a_text_can_be_measured_while_drawing`, `a_program_can_draw_with_the_kit_over_what_it_borrows` (`Sketch`, the same drawing outside a tree of elements), `a_ring_and_a_border_are_drawn_as_egui_draws_them`, `a_path_and_triangles_are_drawn_as_they_are_given`, `a_paragraph_is_laid_out_in_a_named_face_and_drawn_where_it_is_put` (faces named at run time, alignment and direction), `spans_keep_their_own_colours_and_can_be_drawn_over_in_one`, `part_of_a_picture_of_the_hosts_is_stretched_over_a_rectangle`, `a_shadow_is_the_one_egui_casts`, and the pictures and faces of the host tests | gradients other than left to right |
| Text shown | 1 | host tests | styles inside a text, ellipsis, selecting text that is not a field |
| Text editing: selection, undo, clipboard, mouse and keys, both directions of writing, masked for passwords | 1 | `tests/field.rs`; key by key against egui's own field: `tests/text_field.rs`, 150 random sessions in each run and 3,000 (180,000 steps) once by hand | a menu of its own, the primary selection of X11, tabs written with the Tab key, styles inside the text |
| Numbers that are dragged, stepped with the arrows or written | 1 | `tests/number.rs` | units around the number, decimals that follow the screen as egui's do |
| Input methods (IME) | 1 | host tests of a composition shown, committed and dropped | a session with a real input method on each system |
| Lists with only the rows in view | 1 | `a_list_of_millions_holds_only_the_rows_in_view`, `a_list_with_a_gap_has_none_after_its_last_row`, `rows::tests` for explicit heights, `view::measure::tests` for natural heights and scroll anchoring | real panels, changing the row count in variable lists |
| Scrolling anything, scroll bars | 1 | `a_scroll_bar_shows_and_moves_its_content`, `a_scroll_bar_rests_thin_and_answers_in_all_its_width`, `the_keyboard_brings_what_it_reaches_into_view` | horizontal bars |
| Anything of egui's in a part that scrolls (`Pane`) | 1 | `tests/pane.rs` of the host, next to egui's `ScrollArea`: the same gestures in each direction and in both, the same room, the bars, a finger, what its contents ask to have in view, one inside another | its bar at the left in right-to-left interfaces, a device test of touch |
| Inertia and the bounce at an end | 1 | `motion::tests`, `a_trackpad_stretches_the_end_of_a_list_and_a_wheel_does_not`, `momentum_bounces_once_…`, `a_finger_drags_flings_and_catches_a_list_…`, and next to egui's: `a_list_moves_like_a_scroll_area_of_egui` | a real trackpad and a real touch screen |
| Tables with explicit widths and heights | 1 | `view::grid::tests` covers two-axis jumps, fixed headers, frozen rows and columns, merged cells, writing in a cell, resizing by dragging the headings, filling by dragging the corner of the selection, choosing whole columns and rows from them, rectangular selection, edge scrolling, recycling, changed membership and matching full frames | a real panel, a device test of horizontal touch |
| Virtual trees with fixed topology | 1 | `view::outline::tests` covers nested folds, revealing hidden paths, bulk expansion, separate selection and viewport anchors, stable keys, parent navigation, cancelled presses and fresh-frame comparisons | a real panel and editable topology |
| Spreadsheet editing | 0 | | editing across cells |
| Buttons, check boxes, radio buttons, tabs | 1 | `a_button_works_with_the_pointer_and_the_keyboard`, `radio_buttons_and_tabs_hold_one_choice_among_them` | arrow keys inside a group, a look taken from nodalia-design |
| Disabled parts, pointer shapes | 1 | `what_is_disabled_takes_nothing_and_is_faded`, `the_pointer_takes_the_shape_of_what_it_is_over` | |
| Menus, submenus, dialogs, popups, dropdowns | 1 | `a_secondary_press_opens_a_menu_where_the_pointer_is`, `a_dropdown_shows_its_choice_…`, `a_menu_takes_the_keyboard_…`, `a_dialog_blocks_the_rest_…`, `a_menu_covers_the_rest_of_the_window_…`, `a_submenu_…` | menus of the system, a dropdown that opens on its choice and scrolls a long list |
| Hints on hover | 1 | `a_hint_shows_and_takes_nothing`, `a_hint_opens_after_the_pointer_rests_…` | hints for what has the keyboard, a look taken from nodalia-design |
| Docking, tabs, ribbon | 0 | | |
| Slider | 1 | `a_slider_follows_the_pointer_and_the_keys_within_its_range`, `a_bar_starts_where_the_slider_says`, `a_ramp_takes_the_place_of_the_bar`, `a_double_press_resets_and_two_presses_apart_do_not`, `a_slider_says_while_it_is_held_and_can_leave_the_keyboard_alone`, `a_knob_grows_while_it_is_held_and_then_rests`, `escape_ends_a_drag_and_puts_back_what_it_changed`, `an_upright_slider_goes_up_from_the_bottom`, `a_relative_slider_moves_only_by_a_drag`, `a_dial_turns_to_the_right_and_up`, `a_drag_with_ctrl_is_ten_times_finer`, `a_scale_spaces_the_values_as_it_says` | two knobs |
| Surfaces with a knob that moves both ways | 1 | `tests/pad.rs` | a wheel of colours drawn by Nodui |
| Tiles | 1 | `tiles_share_the_width_and_a_row_is_as_tall_as_its_tallest`, `a_proportion_is_kept_in_whatever_room_there_is` | tiles that are only laid out when in view |
| Things that are chosen, opened, carried away and have a menu | 1 | `tests/item.rs`, `a_screen_reader_opens_a_thing_and_hears_that_it_is_chosen` | choosing several with a rectangle, dropping inside Nodui, carrying with a finger |
| Canvas | 1 | the catalogue | paths, images, zoom and pan |
| Timelines, node editors, plots | 0 | | |
| Keyboard navigation | 1 | `a_press_leaves_the_keyboard_where_it_was_except_on_a_text`, `the_keyboard_goes_round_…`, `tab_comes_in_goes_through_and_goes_out_on_both_sides` | arrow keys in groups other than menus, visible focus rules |
| Screen readers | 1 | `a_screen_reader_finds_and_works_it` covers the focused field. `outline_access` sends AccessKit focus, expand and collapse requests and checks names, levels, selection, active descendant and stale IDs. `assistive_actions_after_a_resize_ignore_unmounted_rows` verifies direct tree requests before repaint | a session with a real reader on each system |
| Mouse and wheel | 1 | host tests for double and triple clicks in text. `display_changes` covers a click before the first paint, clicking across a resize and a scale change, releasing a captured press, cancelling on window focus loss, keeping capture through secondary releases and checking the new accessible bounds | double clicks elsewhere, drag and drop |
| Touch, pens | 1 | horizontal grid pans and press cancellation in `view::grid::tests`, a finger presses, scrolls and flings: `a_finger_on_the_screen_flings_a_list_…` | gestures with more fingers, pressure, tilt |
| Themes, high contrast, scaling | 0 | scaling follows the host | tokens from nodalia-design |
| Animation | 1 | `Ui::tick` and `request_frame`; the scroll bar uses them: `a_scroll_bar_opens_little_by_little_and_then_costs_nothing` | animations for whoever writes an app, and the setting of the system for less motion |
| Own renderer | 0 | | |
| Own window | 0 | | |
| WebAssembly | 1 | compiles for `wasm32-unknown-unknown` (checked by hand, 2026-12-22) | the check in CI, the catalogue in a browser |
| Inspector and profiler | 0 | `Ui::dump` and `Ui::work` say what there is and what an update did | a panel that shows them |

## Where the text field differs from egui's on purpose

- Ctrl+H, K, U and W are left to the app outside macOS.
- Up and Down in a field of one line go on to what holds it. Enter there submits and keeps the focus.
- Tab always moves the focus.
- A selection is kept, but not shown, while the field has no focus.
- Three clicks select the line with its end. Two clicks after the last word never select the end of the line.
- Command+Backspace with a selection erases the selection only.
- A drag selects from its first point, and a press scrolls the field in the same frame.
- `TextField::autofocus` takes the keyboard when the field appears, with everything chosen.

### Text offsets

The host and the fixed-width fallback use the same scalar-to-byte index. ASCII needs no
index allocation. Other text uses one count per 256 bytes once indexed. Fixed layouts
cache their width and seek to the first selected line. The host still shapes text and
handles visual navigation and grapheme boundaries. A scalar is not a displayed glyph.

Triple clicks in both layouts use logical line boundaries, including CR, LF and CRLF.
A selection endpoint inside a UTF-8 scalar is rounded down for this lookup. The host
indexes complete blocks of 64 visual rows on demand when locating the first selected
row. The first visit still reads the preceding rows. A lookup inside an indexed block
reads at most 64 row counts. Painting the selected spans and bidirectional shaping
remain in the host.
