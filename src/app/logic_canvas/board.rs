use super::{
    Drag, Edit, LogicWindow, Menu,
    drawing::{Wire, ink, paint, seed_of, sketch_box},
    graph::{Edge, Node, Place},
    layout::{Camera, HEAD, Pos, Rect, Scene},
    ui::{blue, col, paper, row, subtle},
};
use crate::{theme::*, ui::kit_icon};
use gpui::{prelude::*, *};
use gpui_component::tooltip::Tooltip;
use std::collections::{HashMap, HashSet};

fn pos(p: Point<Pixels>) -> Pos {
    Pos::new(p.x.as_f32(), p.y.as_f32())
}

fn hit_wire(wires: &[Wire], pointer: Pos) -> Option<&str> {
    wires
        .iter()
        .filter_map(|wire| wire.hit_distance(pointer).map(|distance| (wire, distance)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(wire, _)| wire.id.as_str())
}

impl LogicWindow {
    fn context_at(
        &mut self,
        id: &str,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if self.drag.is_some() {
            return;
        }
        self.select(id, cx);
        let pointer = pos(event.position).minus(pos(self.area.get().origin));
        self.open_actions(Some(pointer), w, cx);
    }

    pub(super) fn show_selected(&mut self) {
        let d = &self.current().doc;
        let Some(mut cam) = d.view.cameras.get(&d.view.focus).copied() else {
            return;
        };
        let scene = Scene::build(&d.graph, &d.view);
        let Some(rect) = scene.rects.get(&d.view.selected) else {
            return;
        };
        let area = self.size();
        let r = cam.project(*rect);
        if r.p.x < 15. || r.p.y < 15. || r.right() > area.x - 15. || r.bottom() > area.y - 15. {
            cam.offset = area.scale(0.5).minus(rect.center().scale(cam.zoom));
            self.set_camera(cam);
        }
    }

    fn begin_drag(
        &mut self,
        node: Option<String>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        if let (Some(from), Some(to)) = (&self.link_from, &node) {
            let g = &self.current().doc.graph;
            if g.scope(from) != g.scope(to) {
                self.current_mut().error = "请选择同一层级中的目标节点".into();
                cx.notify();
                return;
            }
            self.begin_edit(Edit::Edge(Edge::new(from, to, "")), window, cx);
            return;
        }
        if let Some(id) = &node {
            self.select(id, cx);
            if event.click_count == 2 {
                self.focus_scope(id, cx);
                return;
            }
        }
        self.menu = Menu::None;
        let d = &self.current().doc;
        let scene = Scene::build(&d.graph, &d.view);
        let cam = self.camera(&scene);
        let origin = if let Some(id) = &node {
            if d.graph.scope(id) == Some(&d.view.focus) && !d.view.expanded.contains(id) {
                scene.rects.get(id).map(|r| r.p).unwrap_or_default()
            } else {
                d.view.loc.coords.get(id).copied().unwrap_or_default()
            }
        } else {
            cam.offset
        };
        self.drag = Some(Drag {
            start: pos(event.position),
            camera: cam,
            origin,
            node,
            before: d.view.loc.clone(),
            moving: false,
        });
        cx.notify();
    }

    fn drag_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let Some(drag) = &mut self.drag else { return };
        let delta = pos(event.position).minus(drag.start);
        if !drag.moving && delta.x.hypot(delta.y) < 3. {
            return;
        }
        drag.moving = true;
        let view = &mut self.docs[self.active].doc.view;
        let cam = view
            .cameras
            .entry(view.focus.clone())
            .or_insert(drag.camera);
        if let Some(id) = &drag.node {
            view.loc
                .coords
                .insert(id.clone(), drag.origin.plus(delta.scale(1. / cam.zoom)));
            view.loc.pinned.insert(id.clone());
        } else {
            cam.offset = drag.origin.plus(delta);
        }
        cx.notify();
    }

    fn finish_drag(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if drag.moving {
            if drag.node.is_some() {
                self.current_mut().moved(drag.before);
            }
            self.changed(cx);
        } else if drag.node.is_none() {
            self.link_from = None;
            self.select("", cx);
        }
        let id = self.current().doc.id.clone();
        self.finish_pending(&id, cx);
    }

    fn render_node(
        &self,
        node: &Node,
        r: Rect,
        z: f32,
        path: &HashSet<String>,
        group: (bool, usize),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.current();
        let d = &s.doc;
        let (expanded, count) = group;
        let provisional =
            d.graph.node(&node.id) != Some(node) || expanded != d.view.expanded.contains(&node.id);
        let selected = d.view.selected == node.id;
        let changed = s.highlights.contains(&node.id);
        let in_path = path.contains(&node.id);
        let accent = ink(node.kind);
        let bg = paper().blend(accent.opacity(if is_dark() { 0.145 } else { 0.105 }));
        let border = if selected || in_path {
            blue()
        } else if changed {
            ink(super::graph::Kind::Process)
        } else {
            accent.opacity(if is_dark() { 0.5 } else { 0.56 })
        };
        let down = node.id.clone();
        let id = node.id.clone();
        let context_id = node.id.clone();
        let label = node.title.clone();
        let mut title = label.clone();
        for (name, value) in [("输入", &node.input), ("输出", &node.output)] {
            if !value.is_empty() {
                title.push_str(&format!(
                    "\n{name}　{}",
                    value.chars().take(60).collect::<String>()
                ));
            }
        }
        let hint = if node.detail.is_empty() {
            if node.output.is_empty() {
                node.kind.label().to_string()
            } else {
                node.output.clone()
            }
        } else {
            node.detail.clone()
        };
        let mut card = col()
            .id(format!("logic-node-{}", node.id))
            .debug_selector(move || format!("logic-node-{id}"))
            .aria_label(label)
            .absolute()
            .left(px(r.p.x))
            .top(px(r.p.y))
            .w(px(r.w))
            .h(px(if expanded { HEAD * z } else { r.h }))
            .rounded(px(13. * z))
            .justify_center()
            .gap(px(7. * z))
            .px(px(13. * z))
            .cursor(if provisional {
                CursorStyle::Arrow
            } else if self.link_from.is_some() {
                CursorStyle::Crosshair
            } else {
                CursorStyle::OpenHand
            })
            .when(!expanded, |card| {
                card.bg(bg)
                    .hover(|s| s.bg(bg.blend(accent.opacity(0.08))))
            })
            .tooltip(move |w, cx| Tooltip::new(crate::app::assistant::redact(&title)).build(w, cx))
            .when(!provisional, |card| {
                card.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e, w, cx| this.context_at(&context_id, e, w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e, w, cx| {
                        this.begin_drag(Some(down.clone()), e, w, cx);
                    }),
                )
            });
        let mut heading = row()
            .gap(px(8. * z))
            .w_full()
            .child(kit_icon(node.kind.icon(), 18. * z, accent).flex_none())
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_size(px(15.5 * z))
                    .line_height(px(22. * z))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .text_color(fg_color())
                    .child(node.title.clone()),
            );
        if !provisional {
            let id = node.id.clone();
            let selector = format!("logic-toggle-{id}");
            let tip = if expanded {
                "折叠内部步骤 · 空格"
            } else {
                "原地展开 · 空格"
            };
            heading = heading.child(
                row()
                    .id(format!("logic-toggle-{id}"))
                    .debug_selector(move || selector.clone().into())
                    .flex_none()
                    .aria_label(tip)
                    .h(px(25. * z))
                    .gap(px(2. * z))
                    .px(px(3. * z))
                    .rounded(px(5. * z))
                    .cursor_pointer()
                    .hover(|s| s.bg(accent.opacity(0.18)))
                    .text_color(accent)
                    .text_size(px(12. * z))
                    .when(count > 0, |s| s.child(count.to_string()))
                    .child(kit_icon(
                        if expanded {
                            "chevron-up"
                        } else {
                            "chevron-down"
                        },
                        14. * z,
                        accent,
                    ))
                    .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, w, cx| {
                            cx.stop_propagation();
                            w.focus(&this.focus, cx);
                            this.link_from = None;
                            this.select(&id, cx);
                            this.toggle(&id, cx);
                        }),
                    ),
            );
        }
        // 节点外框改用手绘描线，选中或刚改动时描得更重。
        let outline_seed = seed_of(&node.id);
        let outline_weight = if selected || changed { 2.3 } else { 1.5 } * z.clamp(0.7, 1.3);
        card = card
            .when(!expanded, |card| {
                card.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            sketch_box(bounds, 13. * z, border, outline_weight, outline_seed, window)
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(heading);
        if !expanded {
            card = card.child(
                div()
                    .w_full()
                    .line_clamp(2)
                    .text_color(fg_secondary())
                    .text_size(px(12.5 * z))
                    .line_height(px(18. * z))
                    .child(hint.replace(['\n', '\r'], " ")),
            );
        } else if count == 0 {
            let id = node.id.clone();
            let selector = format!("logic-add-child-{id}");
            let allowed = d.graph.can_add_inside(&id);
            card = card.child(
                row()
                    .id(format!("logic-add-child-{id}"))
                    .debug_selector(move || selector.clone().into())
                    .aria_label(if allowed {
                        "添加内部步骤"
                    } else {
                        "已达到嵌套上限"
                    })
                    .absolute()
                    .left(px(16. * z))
                    .right(px(16. * z))
                    .top(px(HEAD * z))
                    .h(px(r.h - (HEAD + 16.) * z))
                    .rounded(px(10. * z))
                    .bg(subtle())
                    .gap(px(5. * z))
                    .text_size(px(13. * z))
                    .text_color(fg_secondary())
                    .justify_center()
                    .when_else(
                        allowed,
                        |s| {
                            s.cursor_pointer()
                                .hover(|s| s.bg(blue().opacity(0.14)))
                                .child(kit_icon("plus", 15. * z, accent))
                                .child("添加内部步骤")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, w, cx| {
                                        cx.stop_propagation();
                                        this.begin_edit(Edit::New(Place::Child(id.clone())), w, cx);
                                    }),
                                )
                        },
                        |s| s.child("已达到嵌套上限"),
                    ),
            );
        }
        if self
            .drawing
            .as_ref()
            .is_some_and(|p| p.added_node(&node.id))
        {
            card.with_animation(
                format!("draw-{}", node.id),
                crate::ui::ease(crate::ui::motion::REVEAL, !cx.reduce_motion()),
                |card, v| card.opacity(0.25 + 0.75 * v),
            )
            .into_any_element()
        } else {
            card.into_any_element()
        }
    }

    fn choose_edge(
        &mut self,
        id: &str,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        w.focus(&self.focus, cx);
        self.link_from = None;
        self.select(id, cx);
        if event.click_count == 2 {
            self.edit_selected(w, cx);
        }
    }

    fn edge_label(
        &self,
        wire: &Wire,
        camera: Camera,
        editable: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mid = wire.middle();
        let z = camera.zoom.clamp(0.68, 1.3);
        let empty = wire.label.is_empty();
        let selected = self.current().doc.view.selected == wire.id;
        let width = if empty {
            19.
        } else {
            (wire
                .label
                .chars()
                .map(|c| if c.is_ascii() { 7. } else { 12. })
                .sum::<f32>()
                + 14.)
                .clamp(29., 108.)
        } * z;
        let color = if selected || wire.active {
            wire.color
        } else {
            fg_secondary()
        };
        let id = wire.id.clone();
        let context_id = id.clone();
        let text = if empty {
            "选择连线，双击编辑".into()
        } else {
            wire.label.clone()
        };
        let mut label = row()
            .id(format!("logic-wire-{id}"))
            .aria_label(text.clone())
            .absolute()
            .left(px(mid.x - width / 2.))
            .top(px(mid.y
                - if !empty && wire.horizontal() {
                    23. * z
                } else {
                    10. * z
                }))
            .w(px(width))
            .h(px(20. * z))
            .justify_center()
            .text_size(px(11.5 * z))
            .line_height(px(16. * z))
            .text_color(color)
            .rounded(px(10. * z))
            .bg(paper())
            .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx));
        if !editable {
            return label
                .child(div().truncate().child(wire.label.clone()))
                .into_any_element();
        }
        label = label
            .cursor_pointer()
            .when(selected || empty, |s| {
                s.border_1().border_color(if selected {
                    blue()
                } else {
                    wire.color.opacity(0.48)
                })
            })
            .hover(|s| s.bg(paper().blend(blue().opacity(0.18))).text_color(blue()))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e, w, cx| this.context_at(&context_id, e, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| this.choose_edge(&id, e, w, cx)),
            );
        label = if empty {
            label.child(kit_icon("link", 10.5 * z, color))
        } else {
            label.child(div().truncate().child(wire.label.clone()))
        };
        label.into_any_element()
    }

    pub(super) fn board(&self, cx: &mut Context<Self>) -> AnyElement {
        let session = self.current();
        let stage = self.area.clone();
        let this = cx.weak_entity();
        let board = col()
            .id("logic-board")
            .debug_selector(|| "logic-board".into())
            .relative()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .bg(paper())
            .child(
                canvas(
                    move |bounds, _, _| stage.replace(bounds),
                    move |bounds, previous, _, cx| {
                        if previous != bounds {
                            let this = this.clone();
                            cx.defer(move |cx| {
                                let _ = this.update(cx, |view, cx| {
                                    if previous.size.width != bounds.size.width {
                                        view.adapt_layout();
                                    }
                                    cx.notify();
                                });
                            });
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        self.annotate.origin.set(self.area.get().origin);
        if session.doc.study.enabled {
            return board
                .child(self.study_canvas(cx))
                .children(self.annotate.tool.map(|_| self.annotate_bar(cx)))
                .into_any_element();
        }
        let original = &session.doc.graph;
        let preview = self
            .live_request(cx)
            .filter(|_| self.drag.is_none() && self.editor.is_none() && self.link_from.is_none())
            .and_then(|task| task.graph_preview(session));
        let mut draft;
        let (graph, view) = if let Some((graph, scope)) = &preview {
            draft = session.doc.view.clone();
            if !scope.is_empty() && *scope != draft.focus {
                draft.expanded.extend(graph.ancestors(scope));
                draft.expanded.insert(scope.to_string());
            }
            draft.reconcile(graph);
            draft.adapt_width(graph, self.size().x);
            (graph.as_ref(), &draft)
        } else {
            (original, &session.doc.view)
        };
        let scene = Scene::build(graph, view);
        let camera = self.camera(&scene);
        let area = self.size();
        let path = graph.path_to(&view.selected);
        let visible = |id: &str| {
            self.drawing
                .as_ref()
                .is_none_or(|drawing| drawing.visible(id))
        };
        let mut anchor = None;
        let mut obstacles = Vec::new();
        let status = self.board_status(scene.order.is_empty(), cx);
        if status.is_some() {
            obstacles.push(Rect {
                p: Pos::default(),
                w: area.x,
                h: 50.,
            });
        }
        let mut groups = Vec::new();
        let mut nodes = Vec::new();
        for id in &scene.order {
            let r = camera.project(scene.rects[id]);
            if !visible(id) || !r.in_view(area.x, area.y) {
                continue;
            }
            if let Some(n) = graph.node(id) {
                if view.selected == *id {
                    anchor = Some(r);
                }
                if view.expanded.contains(id) {
                    groups.push((r, n.kind, view.selected == *id));
                }
                obstacles.push(if view.expanded.contains(id) && graph.has_children(id) {
                    Rect {
                        h: HEAD * camera.zoom,
                        ..r
                    }
                } else {
                    r
                });
                let count = graph
                    .nodes
                    .iter()
                    .filter(|child| child.parent == *id)
                    .count();
                nodes.push(self.render_node(
                    n,
                    r,
                    camera.zoom,
                    &path,
                    (view.expanded.contains(id), count),
                    cx,
                ));
            }
        }
        let mut wires = Vec::new();
        let mut labels = Vec::new();
        let mut lanes = HashMap::new();
        for e in &graph.edges {
            let key = if e.from < e.to {
                (&e.from, &e.to)
            } else {
                (&e.to, &e.from)
            };
            lanes.entry(key).or_insert((0usize, 0usize)).0 += 1;
        }
        for edge in &graph.edges {
            if !visible(&edge.id) || !visible(&edge.from) || !visible(&edge.to) {
                continue;
            }
            let (Some(from), Some(to)) = (scene.rects.get(&edge.from), scene.rects.get(&edge.to))
            else {
                continue;
            };
            let key = if edge.from < edge.to {
                (&edge.from, &edge.to)
            } else {
                (&edge.to, &edge.from)
            };
            let (count, slot) = lanes.get_mut(&key).unwrap();
            let offset = *slot as f32 - (*count as f32 - 1.) / 2.;
            *slot += 1;
            let wire = Wire::new(
                edge,
                camera.project(*from),
                camera.project(*to),
                camera.zoom,
                path.contains(&edge.id),
                session.highlights.contains(&edge.id),
                offset * 36.,
            );
            let mid = wire.middle();
            if view.selected == edge.id {
                let r = Rect {
                    p: mid.minus(Pos::new(0., 20.)),
                    w: 0.,
                    h: 34.,
                };
                if r.in_view(area.x, area.y) {
                    anchor = Some(r);
                }
            }
            if mid.x > -70.
                && mid.y > -20.
                && mid.x < area.x + 70.
                && mid.y < area.y + 20.
                && (camera.zoom > 0.46 || !wire.label.is_empty())
            {
                let editable = original.edge(&edge.id) == Some(edge);
                if editable || !wire.label.is_empty() {
                    labels.push(self.edge_label(&wire, camera, editable, cx));
                }
            }
            wires.push(wire);
        }
        let wires = std::rc::Rc::new(wires);
        let selectable = if preview.is_some() {
            std::rc::Rc::new(
                wires
                    .iter()
                    .filter(|w| original.edge(&w.id) == graph.edge(&w.id))
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        } else {
            wires.clone()
        };
        let context_wires = selectable.clone();
        let surface = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                paint(bounds, camera, &groups, &wires, window);
            },
        )
        .absolute()
        .inset_0();
        board
            .cursor(if self.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                    let pointer = pos(event.position).minus(pos(this.area.get().origin));
                    let id = hit_wire(&context_wires, pointer).unwrap_or_default();
                    this.context_at(id, event, w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, w, cx| {
                    let pointer = pos(event.position).minus(pos(this.area.get().origin));
                    if let Some(id) = hit_wire(&selectable, pointer) {
                        this.choose_edge(id, event, w, cx);
                    } else {
                        this.begin_drag(None, event, w, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(Self::drag_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_drag))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                if this.drag.is_some() {
                    return;
                }
                let delta = pos(event.delta.pixel_delta(px(28.)));
                let pivot = pos(event.position).minus(pos(this.area.get().origin));
                if event.modifiers.shift || delta.x.abs() > delta.y.abs() {
                    let d = &this.current().doc;
                    let mut camera = this.camera(&Scene::build(&d.graph, &d.view));
                    let movement = if event.modifiers.shift {
                        Pos::new(delta.y + delta.x, 0.)
                    } else {
                        delta
                    };
                    camera.offset = camera.offset.plus(movement);
                    this.set_camera(camera);
                    this.changed(cx);
                } else {
                    this.zoom((delta.y * 0.0028).clamp(-0.25, 0.25).exp(), pivot, cx);
                }
                cx.stop_propagation();
            }))
            .child(surface)
            .children(labels)
            .children(nodes)
            .when(
                scene.order.is_empty() && !self.running.contains_key(&session.doc.id),
                |s| s.child(self.empty_board(cx)),
            )
            .when_some(
                anchor.filter(|_| {
                    preview.is_none()
                        && self.menu == Menu::None
                        && self.editor.is_none()
                        && self.drawing.is_none()
                        && self.link_from.is_none()
                        && !self.drag.as_ref().is_some_and(|d| d.moving)
                }),
                |s, r| s.child(self.selection_bar(r, &obstacles, cx)),
            )
            .children(status)
            .children(self.board_overlay(camera, cx))
            .children(self.annotate.tool.map(|_| self.annotate_bar(cx)))
            .into_any_element()
    }
}
