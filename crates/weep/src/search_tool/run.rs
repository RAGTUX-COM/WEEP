use super::Overrides;
use gpui::{AnyWindowHandle, App, AppContext, Context, FocusHandle, Subscription, Task, Window};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use weep_search::{GrepOptions, GrepQuery, Results};

/// Dropping the task cancels a pending delay. The worker checks a weak
/// reference to stop a synchronous walk that has already started.
#[derive(Default)]
pub(crate) struct SearchRun {
    pub results: Results,
    pub error: Option<String>,
    pending: Option<(Task<()>, Arc<()>)>,
    open: Option<PendingOpen>,
}

enum Scan {
    Query(String, GrepOptions),
    Edited(Results, HashSet<PathBuf>),
}

struct PendingOpen {
    split: bool,
    window: AnyWindowHandle,
    field: FocusHandle,
    _blur: Subscription,
}

impl SearchRun {
    pub fn searching(&self) -> bool {
        self.pending.is_some()
    }

    pub fn open_when_ready<T: 'static>(
        &mut self,
        split: bool,
        field: FocusHandle,
        window: &mut Window,
        cx: &mut Context<T>,
        run: fn(&mut T) -> &mut Self,
    ) {
        let blur = cx.on_blur(&field, window, move |this, _, _| run(this).cancel_open());
        self.open = Some(PendingOpen {
            split,
            window: window.window_handle(),
            field,
            _blur: blur,
        });
    }

    pub fn cancel_open(&mut self) {
        self.open = None;
    }

    pub fn finish(&mut self, result: Self, cx: &mut App) -> Option<bool> {
        let request = self.open.take();
        *self = result;
        let request = request?;
        // A background window can change its focused field without emitting a blur.
        let focused = request
            .window
            .update(cx, |_, window, _| request.field.is_focused(window))
            .ok()?;
        focused.then_some(request.split)
    }

    pub fn start<T: 'static>(
        root: &Path,
        overrides: &Overrides,
        text: String,
        options: GrepOptions,
        debounce: bool,
        cx: &mut Context<T>,
        done: impl FnOnce(&mut T, Self, &mut Context<T>) + 'static,
    ) -> Self {
        cx.notify();
        if text.is_empty() {
            return Self::default();
        }
        Self {
            pending: Some(Self::launch(
                root,
                overrides,
                Scan::Query(text, options),
                debounce,
                cx,
                done,
            )),
            ..Self::default()
        }
    }

    pub(super) fn cancel(&mut self) {
        self.pending = None;
        self.cancel_open();
    }

    pub(super) fn refresh<T: 'static>(
        &mut self,
        root: &Path,
        overrides: &Overrides,
        files: &HashSet<PathBuf>,
        cx: &mut Context<T>,
        done: impl FnOnce(&mut T, Self, &mut Context<T>) + 'static,
    ) {
        let scan = Scan::Edited(self.results.clone(), files.clone());
        self.pending = Some(Self::launch(root, overrides, scan, true, cx, done));
    }

    fn launch<T: 'static>(
        root: &Path,
        overrides: &Overrides,
        scan: Scan,
        debounce: bool,
        cx: &mut Context<T>,
        done: impl FnOnce(&mut T, Self, &mut Context<T>) + 'static,
    ) -> (Task<()>, Arc<()>) {
        let root = root.to_path_buf();
        let overrides = overrides.clone();
        let active = Arc::new(());
        let owner = Arc::downgrade(&active);
        let task = cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
            }
            let documents = cx.update(|cx| overrides(cx));
            let found = cx
                .background_spawn(async move {
                    let open = |path: &Path| documents.get(path).map(ToString::to_string);
                    let cancelled = || owner.strong_count() == 0;
                    match scan {
                        Scan::Query(text, options) => {
                            GrepQuery::new(&text, options).and_then(|query| {
                                Results::search_with(query, &root, &open, &cancelled)
                            })
                        }
                        Scan::Edited(results, changed) => {
                            results.refresh_with(&root, &changed, &open, &cancelled)
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let mut run = Self::default();
                match found {
                    Ok(Some(results)) => run.results = results,
                    Ok(None) => return,
                    Err(error) => run.error = Some(error),
                }
                done(this, run, cx);
                cx.notify();
            });
        });
        (task, active)
    }
}
