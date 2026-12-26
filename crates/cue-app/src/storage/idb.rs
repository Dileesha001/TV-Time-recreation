//! Browser IndexedDB backend for [`cue_core::Store`] with schema versioning and migrations.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;
use web_sys::{
    IdbCursorWithValue, IdbDatabase, IdbKeyRange, IdbOpenDbRequest, IdbRequest, IdbTransaction,
    IdbTransactionMode, IdbVersionChangeEvent,
};

use cue_core::{StoreError, StoreResult};

use super::codec::{
    ALL_STORES, DB_NAME, KeyedStore, KvStoreEngine, META_SCHEMA_KEY, SCHEMA_VERSION, STORE_META,
};

fn js_err(context: &str, err: JsValue) -> StoreError {
    let detail = err
        .as_string()
        .or_else(|| {
            js_sys::JSON::stringify(&err)
                .ok()
                .and_then(|s| s.as_string())
        })
        .unwrap_or_else(|| "unknown JS error".to_string());
    StoreError::Backend(format!("{context}: {detail}"))
}

struct SignalState<T> {
    result: Option<StoreResult<T>>,
    waker: Option<Waker>,
}

impl<T> Default for SignalState<T> {
    fn default() -> Self {
        Self {
            result: None,
            waker: None,
        }
    }
}

struct EventFuture<T> {
    state: Rc<RefCell<SignalState<T>>>,
}

impl<T> Future for EventFuture<T> {
    type Output = StoreResult<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut guard = self.state.borrow_mut();
        if let Some(res) = guard.result.take() {
            return Poll::Ready(res);
        }
        guard.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

fn finish_state<T>(state: &Rc<RefCell<SignalState<T>>>, outcome: StoreResult<T>) {
    let waker = {
        let mut guard = state.borrow_mut();
        guard.result = Some(outcome);
        guard.waker.take()
    };
    if let Some(w) = waker {
        w.wake();
    }
}

async fn await_request(req: IdbRequest) -> StoreResult<JsValue> {
    let state: Rc<RefCell<SignalState<JsValue>>> = Rc::new(RefCell::new(SignalState::default()));

    let ok_state = state.clone();
    let ok_req = req.clone();
    let on_success = Closure::once(move || match ok_req.result() {
        Ok(val) => finish_state(&ok_state, Ok(val)),
        Err(err) => finish_state(&ok_state, Err(js_err("idb request result", err))),
    });

    let err_state = state.clone();
    let err_req = req.clone();
    let on_error = Closure::once(move || {
        let msg = err_req
            .error()
            .ok()
            .flatten()
            .map(|e| e.message())
            .unwrap_or_else(|| "IndexedDB request failed".to_string());
        finish_state(&err_state, Err(StoreError::Backend(msg)));
    });

    req.set_onsuccess(Some(on_success.as_ref().unchecked_ref()));
    req.set_onerror(Some(on_error.as_ref().unchecked_ref()));

    let outcome = EventFuture { state }.await;
    req.set_onsuccess(None);
    req.set_onerror(None);
    drop(on_success);
    drop(on_error);
    outcome
}

struct TxCompletion {
    tx: IdbTransaction,
    state: Rc<RefCell<SignalState<()>>>,
    _on_complete: Closure<dyn FnMut()>,
    _on_error: Closure<dyn FnMut()>,
    _on_abort: Closure<dyn FnMut()>,
}

impl TxCompletion {
    /// Attaches `complete`/`error`/`abort` listeners synchronously before any `.await`
    /// so Safari, Firefox, and fast commits cannot drop transaction completion events.
    fn attach(tx: IdbTransaction) -> Self {
        let state: Rc<RefCell<SignalState<()>>> = Rc::new(RefCell::new(SignalState::default()));

        let ok_state = state.clone();
        let on_complete = Closure::once(move || {
            finish_state(&ok_state, Ok(()));
        });

        let err_state = state.clone();
        let err_tx = tx.clone();
        let on_error = Closure::once(move || {
            let msg = err_tx
                .error()
                .map(|e| e.message())
                .unwrap_or_else(|| "IndexedDB transaction failed".to_string());
            finish_state(&err_state, Err(StoreError::Backend(msg)));
        });

        let abort_state = state.clone();
        let on_abort = Closure::once(move || {
            finish_state(
                &abort_state,
                Err(StoreError::Backend(
                    "IndexedDB transaction aborted".to_string(),
                )),
            );
        });

        tx.set_oncomplete(Some(on_complete.as_ref().unchecked_ref()));
        tx.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        tx.set_onabort(Some(on_abort.as_ref().unchecked_ref()));

        Self {
            tx,
            state,
            _on_complete: on_complete,
            _on_error: on_error,
            _on_abort: on_abort,
        }
    }

    async fn wait(self) -> StoreResult<()> {
        EventFuture {
            state: self.state.clone(),
        }
        .await
    }
}

impl Drop for TxCompletion {
    fn drop(&mut self) {
        self.tx.set_oncomplete(None);
        self.tx.set_onerror(None);
        self.tx.set_onabort(None);
    }
}

/// Applies forward-only schema migrations when opening IndexedDB.
fn run_migrations(db: &IdbDatabase, old_version: u32) -> Result<(), JsValue> {
    if old_version < SCHEMA_VERSION {
        let existing = db.object_store_names();
        for store_name in ALL_STORES {
            if !existing.contains(store_name) {
                db.create_object_store(store_name)?;
            }
        }
    }
    Ok(())
}

/// IndexedDB-backed [`KvStoreEngine`].
#[derive(Clone)]
pub struct IndexedDbEngine {
    db: IdbDatabase,
}

impl IndexedDbEngine {
    /// Opens `"cue-db"` at [`SCHEMA_VERSION`], running migrations when needed.
    pub async fn open() -> StoreResult<Self> {
        let window = web_sys::window()
            .ok_or_else(|| StoreError::Backend("browser window unavailable".to_string()))?;
        let factory = window
            .indexed_db()
            .map_err(|err| js_err("indexedDB unavailable", err))?
            .ok_or_else(|| StoreError::Backend("indexedDB is disabled".to_string()))?;

        let open_req: IdbOpenDbRequest = factory
            .open_with_u32(DB_NAME, SCHEMA_VERSION)
            .map_err(|err| js_err("open indexedDB", err))?;

        let state: Rc<RefCell<SignalState<IdbDatabase>>> =
            Rc::new(RefCell::new(SignalState::default()));

        let upgrade_err_state = state.clone();
        let on_upgrade = Closure::wrap(Box::new(move |evt: IdbVersionChangeEvent| {
            let old_version = evt.old_version() as u32;
            let req = evt
                .target()
                .and_then(|t| t.dyn_into::<IdbOpenDbRequest>().ok());
            if let Some(open) = req
                && let Ok(res) = open.result()
                && let Ok(db) = res.dyn_into::<IdbDatabase>()
                && let Err(err) = run_migrations(&db, old_version)
            {
                finish_state(&upgrade_err_state, Err(js_err("indexedDB migration", err)));
            }
        }) as Box<dyn FnMut(IdbVersionChangeEvent)>);

        let ok_state = state.clone();
        let ok_req = open_req.clone();
        let on_success = Closure::once(move || match ok_req.result() {
            Ok(val) => match val.dyn_into::<IdbDatabase>() {
                Ok(db) => finish_state(&ok_state, Ok(db)),
                Err(err) => finish_state(&ok_state, Err(js_err("cast IdbDatabase", err))),
            },
            Err(err) => finish_state(&ok_state, Err(js_err("open indexedDB result", err))),
        });

        let err_state = state.clone();
        let err_req = open_req.clone();
        let on_error = Closure::once(move || {
            let msg = err_req
                .error()
                .ok()
                .flatten()
                .map(|e| e.message())
                .unwrap_or_else(|| "Failed to open IndexedDB".to_string());
            finish_state(&err_state, Err(StoreError::Backend(msg)));
        });

        let blocked_state = state.clone();
        let on_blocked = Closure::once(move || {
            finish_state(
                &blocked_state,
                Err(StoreError::Backend(
                    "IndexedDB upgrade blocked by another open tab".to_string(),
                )),
            );
        });

        open_req.set_onupgradeneeded(Some(on_upgrade.as_ref().unchecked_ref()));
        open_req.set_onsuccess(Some(on_success.as_ref().unchecked_ref()));
        open_req.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        open_req.set_onblocked(Some(on_blocked.as_ref().unchecked_ref()));

        let db = EventFuture { state }.await?;
        open_req.set_onupgradeneeded(None);
        open_req.set_onsuccess(None);
        open_req.set_onerror(None);
        open_req.set_onblocked(None);
        drop(on_upgrade);
        drop(on_success);
        drop(on_error);
        drop(on_blocked);

        let engine = Self { db };
        // Persist active schema version in meta store for diagnostics/future upgrades.
        engine
            .put_raw(STORE_META, META_SCHEMA_KEY, SCHEMA_VERSION.to_string())
            .await?;
        Ok(engine)
    }

    async fn collect_cursor(
        &self,
        store_name: &str,
        range: Option<(&str, &str)>,
        delete_matches: bool,
    ) -> StoreResult<Vec<(String, String)>> {
        let mode = if delete_matches {
            IdbTransactionMode::Readwrite
        } else {
            IdbTransactionMode::Readonly
        };
        let tx = self
            .db
            .transaction_with_str_and_mode(store_name, mode)
            .map_err(|err| js_err("open cursor transaction", err))?;
        let tx_done = delete_matches.then(|| TxCompletion::attach(tx.clone()));
        let store = tx
            .object_store(store_name)
            .map_err(|err| js_err("object_store", err))?;

        let cursor_req = match range {
            Some((start, end)) => {
                let key_range =
                    IdbKeyRange::bound(&JsValue::from_str(start), &JsValue::from_str(end))
                        .map_err(|err| js_err("IdbKeyRange::bound", err))?;
                store
                    .open_cursor_with_range(&key_range)
                    .map_err(|err| js_err("open_cursor_with_range", err))?
            }
            None => store
                .open_cursor()
                .map_err(|err| js_err("open_cursor", err))?,
        };

        let items: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
        let state: Rc<RefCell<SignalState<()>>> = Rc::new(RefCell::new(SignalState::default()));

        let items_ref = items.clone();
        let req_ref = cursor_req.clone();
        let ok_state = state.clone();
        let on_success = Closure::wrap(Box::new(move || {
            let val = match req_ref.result() {
                Ok(v) => v,
                Err(err) => {
                    finish_state(&ok_state, Err(js_err("cursor result", err)));
                    return;
                }
            };
            if val.is_null() || val.is_undefined() {
                finish_state(&ok_state, Ok(()));
                return;
            }
            let cursor: IdbCursorWithValue = match val.dyn_into() {
                Ok(c) => c,
                Err(err) => {
                    finish_state(&ok_state, Err(js_err("cast IdbCursorWithValue", err)));
                    return;
                }
            };
            if let (Ok(key_js), Ok(val_js)) = (cursor.key(), cursor.value())
                && let (Some(key), Some(body)) = (key_js.as_string(), val_js.as_string())
            {
                items_ref.borrow_mut().push((key, body));
            }
            if delete_matches && let Err(err) = cursor.delete() {
                finish_state(&ok_state, Err(js_err("cursor delete", err)));
                return;
            }
            if let Err(err) = cursor.continue_() {
                finish_state(&ok_state, Err(js_err("cursor continue", err)));
            }
        }) as Box<dyn FnMut()>);

        let err_state = state.clone();
        let err_req = cursor_req.clone();
        let on_error = Closure::once(move || {
            let msg = err_req
                .error()
                .ok()
                .flatten()
                .map(|e| e.message())
                .unwrap_or_else(|| "IndexedDB cursor failed".to_string());
            finish_state(&err_state, Err(StoreError::Backend(msg)));
        });

        cursor_req.set_onsuccess(Some(on_success.as_ref().unchecked_ref()));
        cursor_req.set_onerror(Some(on_error.as_ref().unchecked_ref()));

        let cursor_outcome = EventFuture { state }.await;
        cursor_req.set_onsuccess(None);
        cursor_req.set_onerror(None);
        drop(on_success);
        drop(on_error);
        cursor_outcome?;

        if let Some(done) = tx_done {
            done.wait().await?;
        }
        let collected = items.borrow().clone();
        Ok(collected)
    }
}

impl KvStoreEngine for IndexedDbEngine {
    async fn get_raw(&self, store_name: &str, key: &str) -> StoreResult<Option<String>> {
        let tx = self
            .db
            .transaction_with_str_and_mode(store_name, IdbTransactionMode::Readonly)
            .map_err(|err| js_err("get transaction", err))?;
        let store = tx
            .object_store(store_name)
            .map_err(|err| js_err("object_store", err))?;
        let req = store
            .get(&JsValue::from_str(key))
            .map_err(|err| js_err("store.get", err))?;
        let val = await_request(req).await?;
        if val.is_null() || val.is_undefined() {
            Ok(None)
        } else {
            Ok(val.as_string())
        }
    }

    async fn put_raw(&self, store_name: &str, key: &str, val: String) -> StoreResult<()> {
        let tx = self
            .db
            .transaction_with_str_and_mode(store_name, IdbTransactionMode::Readwrite)
            .map_err(|err| js_err("put transaction", err))?;
        let tx_done = TxCompletion::attach(tx.clone());
        let store = tx
            .object_store(store_name)
            .map_err(|err| js_err("object_store", err))?;
        let _ = store
            .put_with_key(&JsValue::from_str(&val), &JsValue::from_str(key))
            .map_err(|err| js_err("store.put", err))?;
        tx_done.wait().await
    }

    async fn put_batch_raw(
        &self,
        store_name: &str,
        entries: Vec<(String, String)>,
    ) -> StoreResult<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let tx = self
            .db
            .transaction_with_str_and_mode(store_name, IdbTransactionMode::Readwrite)
            .map_err(|err| js_err("batch put transaction", err))?;
        let tx_done = TxCompletion::attach(tx.clone());
        let store = tx
            .object_store(store_name)
            .map_err(|err| js_err("object_store", err))?;
        for (key, val) in entries {
            let _ = store
                .put_with_key(&JsValue::from_str(&val), &JsValue::from_str(&key))
                .map_err(|err| js_err("batch store.put", err))?;
        }
        tx_done.wait().await
    }

    async fn delete_raw(&self, store_name: &str, key: &str) -> StoreResult<bool> {
        let existed = self.get_raw(store_name, key).await?.is_some();
        if !existed {
            return Ok(false);
        }
        let tx = self
            .db
            .transaction_with_str_and_mode(store_name, IdbTransactionMode::Readwrite)
            .map_err(|err| js_err("delete transaction", err))?;
        let tx_done = TxCompletion::attach(tx.clone());
        let store = tx
            .object_store(store_name)
            .map_err(|err| js_err("object_store", err))?;
        let _ = store
            .delete(&JsValue::from_str(key))
            .map_err(|err| js_err("store.delete", err))?;
        tx_done.wait().await?;
        Ok(true)
    }

    async fn list_raw(
        &self,
        store_name: &str,
        range: Option<(&str, &str)>,
    ) -> StoreResult<Vec<(String, String)>> {
        self.collect_cursor(store_name, range, false).await
    }

    async fn delete_range(
        &self,
        store_name: &str,
        start: &str,
        end: &str,
    ) -> StoreResult<Vec<(String, String)>> {
        self.collect_cursor(store_name, Some((start, end)), true)
            .await
    }

    async fn clear_all_stores(&self) -> StoreResult<()> {
        for store_name in ALL_STORES {
            if store_name == STORE_META {
                continue;
            }
            let tx = self
                .db
                .transaction_with_str_and_mode(store_name, IdbTransactionMode::Readwrite)
                .map_err(|err| js_err("clear transaction", err))?;
            let tx_done = TxCompletion::attach(tx.clone());
            let store = tx
                .object_store(store_name)
                .map_err(|err| js_err("object_store", err))?;
            let _ = store.clear().map_err(|err| js_err("store.clear", err))?;
            tx_done.wait().await?;
        }
        Ok(())
    }
}

pub type IndexedDbStore = KeyedStore<IndexedDbEngine>;

pub async fn open_indexed_db_store() -> StoreResult<IndexedDbStore> {
    let engine = IndexedDbEngine::open().await?;
    Ok(KeyedStore::new(engine))
}
