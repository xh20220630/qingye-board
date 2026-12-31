use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Location {
    Page(usize),
    Entertainment(entertainment::Tab),
    Server { id: Option<String>, tab: usize },
}

impl Location {
    fn current(app: &GxboardApp) -> Self {
        let ops = &app.features.ops;
        match app.route {
            Route::Entertainment => Self::Entertainment(app.features.entertainment.tab),
            Route::Ops if ops.detail.server_open || ops.tab != 0 => Self::Server {
                id: if matches!(ops.tab, 4 | 5) {
                    None
                } else {
                    ops.selected_ssh.clone()
                },
                tab: ops.tab,
            },
            _ => Self::Page(app.desktop.page() as usize),
        }
    }

    fn valid(&self, app: &GxboardApp) -> bool {
        let ops = &app.features.ops;
        match self {
            Self::Server { tab: 4 | 5, .. } => true,
            Self::Server { id: Some(id), tab } => {
                ops.selected_ssh.as_ref() == Some(id)
                    && ops.detail.sessions.contains(id)
                    && (*tab != ops_ui::SHELL || app.has_terminal_tab())
            }
            Self::Server { id: None, .. } => false,
            _ => true,
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    places: Vec<Location>,
    index: usize,
}

impl History {
    fn record(&mut self, next: Location) {
        if self.places.get(self.index) == Some(&next) {
            return;
        }
        self.places.truncate(self.index + 1);
        if self.places.len() == 48 {
            self.places.remove(0);
        }
        self.places.push(next);
        self.index = self.places.len() - 1;
    }

    fn target(&self, forward: bool, app: &GxboardApp) -> Option<usize> {
        let mut i = self.index;
        loop {
            i = if forward { i + 1 } else { i.checked_sub(1)? };
            let item = self.places.get(i)?;
            if Some(item) != self.places.get(self.index) && item.valid(app) {
                return Some(i);
            }
        }
    }
}

impl GxboardApp {
    pub(super) fn record_location(&mut self) {
        let next = Location::current(self);
        self.features.studio.history.record(next);
    }

    pub(super) fn can_travel(&self, forward: bool) -> bool {
        !self.nav_locked()
            && !self.features.studio.palette
            && self.features.studio.history.target(forward, self).is_some()
    }

    pub(super) fn travel(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.can_travel(forward) {
            return;
        }
        let Some(index) = self.features.studio.history.target(forward, self) else {
            return;
        };
        let history = &mut self.features.studio.history;
        history.index = index;
        // 只恢复页面位置。旧快捷命令、连接、网络请求与终端输入均不重放。
        match history.places[index].clone() {
            Location::Page(2) => {
                self.go(Route::Ops, cx);
                self.features.ops.tab = 0;
                self.features.ops.detail.server_open = false;
            }
            Location::Page(i) => self.visit_page(i, cx),
            Location::Entertainment(tab) => self.show_entertainment(tab, cx),
            Location::Server { tab, .. } => {
                self.go(Route::Ops, cx);
                self.features.ops.tab = tab;
                self.features.ops.detail.server_open = true;
                self.features.ops.detail.files = tab == 0;
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{History, Location};

    #[test]
    fn redraws_preserve_forward_history_and_a_new_choice_replaces_it() {
        let mut h = History::default();
        h.record(Location::Page(0));
        h.record(Location::Page(4));
        h.record(Location::Page(1));
        h.index = 1;
        h.record(Location::Page(4));
        assert_eq!(h.places.len(), 3);
        h.record(Location::Page(8));
        assert_eq!(
            h.places,
            [Location::Page(0), Location::Page(4), Location::Page(8)]
        );
        for i in 0..80 {
            h.record(Location::Page(i % 9));
        }
        assert_eq!(h.places.len(), 48);
        assert_eq!(h.index, 47);
    }
}
