//! Only the SDK handles SAS, QR verification, the key exchange and the trust decision.
use super::*;
mod qr;
use matrix_sdk::{
    encryption::verification::{
        QrVerificationData, QrVerificationState, SasState, VerificationRequest,
        VerificationRequestState as Request,
    },
    ruma::{DeviceId, events::key::verification::VerificationMethod},
};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{Mutex, mpsc, watch};

#[derive(Clone, Copy, PartialEq, uniffi::Enum)]
pub enum CheckAnswer {
    Match,
    Mismatch,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, uniffi::Enum)]
pub enum CheckMode {
    Emoji,
    ShowQr,
    ScanQr,
}

impl CheckMode {
    fn methods(self) -> Vec<VerificationMethod> {
        use VerificationMethod::*;
        match self {
            Self::Emoji => vec![SasV1],
            Self::ShowQr => vec![QrCodeShowV1, ReciprocateV1],
            Self::ScanQr => vec![QrCodeScanV1, ReciprocateV1],
        }
    }

    fn compatible(self, theirs: &[VerificationMethod]) -> bool {
        use VerificationMethod::*;
        match self {
            Self::Emoji => theirs.contains(&SasV1),
            Self::ShowQr => theirs.contains(&QrCodeScanV1) && theirs.contains(&ReciprocateV1),
            Self::ScanQr => theirs.contains(&QrCodeShowV1) && theirs.contains(&ReciprocateV1),
        }
    }
}

enum Input {
    Answer(CheckAnswer),
    Code(Box<QrVerificationData>),
}

#[derive(Clone, uniffi::Enum)]
pub enum CheckState {
    Waiting,
    Qr {
        width: u32,
        modules: Vec<u8>,
    },
    Scan,
    Scanned,
    Compare {
        symbols: Vec<String>,
        #[cfg(feature = "desktop")]
        descriptions: Vec<String>,
    },
    Confirmed,
    Cancelled,
    Done,
    Failed,
}

#[derive(uniffi::Object)]
pub struct DeviceCheck {
    flow_id: String,
    scanning: AtomicBool,
    comparing: AtomicBool,
    updates: Mutex<watch::Receiver<CheckState>>,
    answer: mpsc::Sender<Input>,
}

pub(super) fn sender(request: &VerificationRequest) -> Option<String> {
    if request.is_self_verification()
        && !request.is_passive()
        && let Request::Requested {
            other_device_data,
            their_methods,
        } = request.state()
        && [CheckMode::Emoji, CheckMode::ShowQr, CheckMode::ScanQr]
            .iter()
            .any(|mode| mode.compatible(&their_methods))
    {
        return Some(other_device_data.device_id().to_string());
    }
    None
}

#[uniffi::export]
impl SyncFeed {
    pub fn check_modes(&self, id: String) -> Vec<CheckMode> {
        let pending = self.pending().filter(|r| sender(r).as_ref() == Some(&id));
        let methods = pending.and_then(|r| r.their_supported_methods());
        [CheckMode::Emoji, CheckMode::ShowQr, CheckMode::ScanQr]
            .into_iter()
            .filter(|m| methods.as_ref().is_none_or(|theirs| m.compatible(theirs)))
            .collect()
    }

    pub fn pending_device(&self) -> Option<String> {
        self.pending().as_ref().and_then(sender)
    }
}

#[uniffi::export]
impl Session {
    pub fn verify_device(
        &self,
        id: String,
        mode: CheckMode,
    ) -> Result<Arc<DeviceCheck>, ChatError> {
        if id.trim().is_empty() {
            return Err(ChatError::Verification);
        }
        if self.client.device_id().is_some_and(|d| d.as_str() == id) {
            return Err(ChatError::CurrentDevice);
        }
        let user = self.client.user_id().ok_or(ChatError::Login)?;
        let pending = self
            .sync_feed()
            .pending()
            .filter(|r| sender(r).as_ref() == Some(&id));
        let request = self.runtime.block_on(async {
            let methods = mode.methods();
            if let Some(request) = pending {
                if !mode.compatible(&request.their_supported_methods().unwrap_or_default()) {
                    return Err(ChatError::Verification);
                }
                request
                    .accept_with_methods(methods)
                    .await
                    .map_err(|_| ChatError::Verification)?;
                Ok(request)
            } else {
                let device = self
                    .client
                    .encryption()
                    .get_device(user, <&DeviceId>::from(id.as_str()))
                    .await
                    .ok()
                    .flatten()
                    .ok_or(ChatError::Verification)?;
                device
                    .request_verification_with_methods(methods)
                    .await
                    .map_err(|_| ChatError::Verification)
            }
        })?;
        let (tx, updates) = watch::channel(CheckState::Waiting);
        let (answer, rx) = mpsc::channel(1);
        let flow_id = request.flow_id().to_owned();
        self.runtime.spawn(async move {
            let result =
                tokio::time::timeout(Duration::from_secs(300), run(&request, &id, mode, &tx, rx))
                    .await;
            if let Ok(Ok(state)) = result {
                tx.send_replace(state);
            } else {
                tx.send_replace(CheckState::Failed);
                let _ = request.cancel().await;
            }
        });
        Ok(Arc::new(DeviceCheck {
            flow_id,
            scanning: AtomicBool::new(false),
            comparing: AtomicBool::new(false),
            updates: Mutex::new(updates),
            answer,
        }))
    }
}

#[derive(Clone, uniffi::Record)]
pub struct ContactRequest {
    pub user_id: String,
    pub flow_id: String,
}

fn accepts_emoji(request: &VerificationRequest) -> bool {
    matches!(request.state(), Request::Requested { ref their_methods, .. }
        if CheckMode::Emoji.compatible(their_methods))
}

#[uniffi::export]
impl Session {
    pub fn pending_contacts(&self) -> Vec<ContactRequest> {
        let blocked = organize::blocked_users(&self.client);
        let mut contacts: Vec<_> = self
            .sync_feed()
            .contact_requests()
            .into_iter()
            .filter(|req| accepts_emoji(req) && !blocked.contains(req.other_user_id()))
            .map(|req| ContactRequest {
                user_id: req.other_user_id().to_string(),
                flow_id: req.flow_id().to_owned(),
            })
            .collect();
        contacts.sort_by(|a, b| a.user_id.cmp(&b.user_id));
        contacts
    }

    pub fn user_verified(&self, user_id: String) -> Option<bool> {
        let uid = UserId::parse(&user_id).ok()?;
        if self.client.user_id() == Some(uid.as_ref()) {
            return None;
        }
        self.runtime.block_on(async {
            let identity = self
                .client
                .encryption()
                .get_user_identity(&uid)
                .await
                .ok()??;
            Some(identity.is_verified())
        })
    }

    pub fn verify_user(&self, user_id: String) -> Result<Arc<DeviceCheck>, ChatError> {
        self.contact_check(user_id, None)
    }

    pub fn accept_contact(&self, request: ContactRequest) -> Result<Arc<DeviceCheck>, ChatError> {
        self.contact_check(request.user_id, Some(request.flow_id))
    }
}

impl Session {
    fn contact_check(
        &self,
        user_id: String,
        expected: Option<String>,
    ) -> Result<Arc<DeviceCheck>, ChatError> {
        let uid = UserId::parse(&user_id).map_err(|_| ChatError::Verification)?;
        if self.client.user_id() == Some(uid.as_ref())
            || organize::blocked_users(&self.client).contains(&uid)
        {
            return Err(ChatError::Verification);
        }
        let pending = self
            .sync_feed()
            .contact_requests()
            .into_iter()
            .find(|req| req.other_user_id() == uid && accepts_emoji(req));
        if expected.is_some() && pending.as_ref().map(|req| req.flow_id()) != expected.as_deref() {
            return Err(ChatError::Verification);
        }
        // Sending the encrypted request can exceed the stack of a Swift worker.
        let client = self.client.clone();
        let expected_user = uid.clone();
        let start = self.runtime.spawn(async move {
            if let Some(request) = pending {
                request
                    .accept_with_methods(vec![VerificationMethod::SasV1])
                    .await
                    .map_err(|_| ChatError::Verification)?;
                return Ok(request);
            }
            let identity = client
                .encryption()
                .get_user_identity(&uid)
                .await
                .map_err(|_| ChatError::Verification)?
                .ok_or(ChatError::Verification)?;
            identity
                .request_verification_with_methods(vec![VerificationMethod::SasV1])
                .await
                .map_err(|_| ChatError::Verification)
        });
        let request = self
            .runtime
            .block_on(start)
            .map_err(|_| ChatError::Verification)??;
        let (tx, updates) = watch::channel(CheckState::Waiting);
        let (answer, rx) = mpsc::channel(1);
        let flow_id = request.flow_id().to_owned();
        self.runtime.spawn(async move {
            let result = tokio::time::timeout(
                Duration::from_secs(300),
                run_user(&request, &expected_user, &tx, rx),
            )
            .await;
            if let Ok(Ok(state)) = result {
                tx.send_replace(state);
            } else {
                tx.send_replace(CheckState::Failed);
                let _ = request.cancel().await;
            }
        });
        Ok(Arc::new(DeviceCheck {
            flow_id,
            scanning: AtomicBool::new(false),
            comparing: AtomicBool::new(false),
            updates: Mutex::new(updates),
            answer,
        }))
    }
}

async fn run_user(
    request: &VerificationRequest,
    user: &UserId,
    tx: &watch::Sender<CheckState>,
    mut rx: mpsc::Receiver<Input>,
) -> matrix_sdk::Result<CheckState> {
    let mut presented = None;
    let mut confirmed = false;
    loop {
        match request.state() {
            Request::Cancelled(_) => return Ok(CheckState::Cancelled),
            Request::Done => {
                return Ok(if confirmed {
                    CheckState::Done
                } else {
                    CheckState::Failed
                });
            }
            Request::Ready { their_methods, .. } => {
                if request.other_user_id() != user
                    || !their_methods.contains(&VerificationMethod::SasV1)
                {
                    request.cancel().await?;
                    return Ok(CheckState::Cancelled);
                }
                if request.we_started() {
                    request.start_sas().await?;
                }
            }
            Request::Transitioned { verification } => {
                let Some(flow) = verification.sas() else {
                    request.cancel().await?;
                    return Ok(CheckState::Cancelled);
                };
                if flow.other_user_id() != user {
                    flow.cancel().await?;
                    return Ok(CheckState::Cancelled);
                }
                match flow.state() {
                    SasState::Started { .. } => flow.accept().await?,
                    SasState::KeysExchanged { .. } if presented.is_none() && !confirmed => {
                        let Some(emoji) = flow.emoji() else {
                            flow.cancel().await?;
                            return Ok(CheckState::Cancelled);
                        };
                        tx.send_replace(CheckState::Compare {
                            symbols: emoji.iter().map(|e| e.symbol.to_owned()).collect(),
                            #[cfg(feature = "desktop")]
                            descriptions: emoji.iter().map(|e| e.description.to_owned()).collect(),
                        });
                        presented = Some(flow);
                    }
                    SasState::Cancelled(_) => return Ok(CheckState::Cancelled),
                    SasState::Done { .. } if confirmed => return Ok(CheckState::Done),
                    _ => {}
                }
            }
            _ => {}
        }
        let Ok(answer) = tokio::time::timeout(Duration::from_millis(250), rx.recv()).await else {
            continue;
        };
        match (answer, presented.take()) {
            (Some(Input::Answer(CheckAnswer::Match)), Some(flow)) => {
                flow.confirm().await?;
                confirmed = true;
                tx.send_replace(CheckState::Confirmed);
            }
            (Some(Input::Answer(CheckAnswer::Mismatch)), Some(flow)) => {
                flow.mismatch().await?;
                return Ok(CheckState::Cancelled);
            }
            _ => {
                request.cancel().await?;
                return Ok(CheckState::Cancelled);
            }
        }
    }
}

#[uniffi::export]
impl DeviceCheck {
    pub async fn next(&self) -> Option<CheckState> {
        let mut updates = self.updates.lock().await;
        updates.changed().await.ok()?;
        let state = updates.borrow_and_update().clone();
        self.scanning
            .store(matches!(state, CheckState::Scan), Ordering::Release);
        self.comparing.store(
            matches!(state, CheckState::Compare { .. } | CheckState::Scanned),
            Ordering::Release,
        );
        Some(state)
    }
    pub fn scan(&self, data: Vec<u8>) -> bool {
        if data.len() > 4096 {
            return false;
        }
        let data = if data.starts_with(b"MATRIX") {
            data
        } else if let Some(bytes) = qr::vision_bytes(&data) {
            bytes
        } else {
            return false;
        };
        let Ok(code) = QrVerificationData::from_bytes(data) else {
            return false;
        };
        if code.flow_id() != self.flow_id || !self.scanning.swap(false, Ordering::AcqRel) {
            return false;
        }
        self.answer.try_send(Input::Code(Box::new(code))).is_ok()
    }
    pub fn answer(&self, choice: CheckAnswer) -> bool {
        if !self.comparing.swap(false, Ordering::AcqRel) && choice != CheckAnswer::Cancel {
            return false;
        }
        self.answer.try_send(Input::Answer(choice)).is_ok()
    }
}

async fn run(
    request: &VerificationRequest,
    id: &str,
    mode: CheckMode,
    tx: &watch::Sender<CheckState>,
    mut rx: mpsc::Receiver<Input>,
) -> matrix_sdk::Result<CheckState> {
    // A decision must apply to the exact SDK flow that produced the displayed emojis.
    let mut presented = None;
    let mut confirmed = false;
    loop {
        match request.state() {
            Request::Cancelled(_) => return Ok(CheckState::Cancelled),
            Request::Done => {
                return Ok(if confirmed {
                    CheckState::Done
                } else {
                    CheckState::Failed
                });
            }
            Request::Ready {
                other_device_data,
                their_methods,
                ..
            } => {
                if other_device_data.device_id().as_str() != id || !mode.compatible(&their_methods)
                {
                    request.cancel().await?;
                    return Ok(CheckState::Cancelled);
                }
                if mode != CheckMode::Emoji {
                    return qr::run_qr(request, id, mode, tx, rx).await;
                }
                if request.we_started() {
                    request.start_sas().await?;
                }
            }
            Request::Transitioned { verification } => {
                let Some(flow) = verification.sas() else {
                    request.cancel().await?;
                    return Ok(CheckState::Cancelled);
                };
                if flow.other_device().device_id().as_str() != id {
                    flow.cancel().await?;
                    return Ok(CheckState::Cancelled);
                }
                match flow.state() {
                    SasState::Started { .. } => flow.accept().await?,
                    SasState::KeysExchanged { .. } if presented.is_none() && !confirmed => {
                        let Some(emoji) = flow.emoji() else {
                            flow.cancel().await?;
                            return Ok(CheckState::Cancelled);
                        };
                        tx.send_replace(CheckState::Compare {
                            symbols: emoji.iter().map(|e| e.symbol.to_owned()).collect(),
                            #[cfg(feature = "desktop")]
                            descriptions: emoji.iter().map(|e| e.description.to_owned()).collect(),
                        });
                        presented = Some(flow);
                    }
                    SasState::Cancelled(_) => return Ok(CheckState::Cancelled),
                    SasState::Done { .. } if confirmed => return Ok(CheckState::Done),
                    _ => {}
                }
            }
            _ => {}
        }
        let Ok(answer) = tokio::time::timeout(Duration::from_millis(250), rx.recv()).await else {
            continue;
        };
        match (answer, presented.take()) {
            (Some(Input::Answer(CheckAnswer::Match)), Some(flow)) => {
                flow.confirm().await?;
                confirmed = true;
                tx.send_replace(CheckState::Confirmed);
            }
            (Some(Input::Answer(CheckAnswer::Mismatch)), Some(flow)) => {
                flow.mismatch().await?;
                return Ok(CheckState::Cancelled);
            }
            _ => {
                request.cancel().await?;
                return Ok(CheckState::Cancelled);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qr_requires_complementary_roles_and_reciprocation() {
        use CheckMode::*;
        use VerificationMethod::*;
        for mode in [ShowQr, ScanQr] {
            assert!(!mode.compatible(&mode.methods()));
            assert!(!mode.compatible(&Emoji.methods()));
            assert!(!mode.compatible(&[QrCodeShowV1, QrCodeScanV1]));
        }
        assert!(ShowQr.compatible(&ScanQr.methods()));
        assert!(ScanQr.compatible(&ShowQr.methods()));
        assert!(Emoji.compatible(&Emoji.methods()));
    }

    #[test]
    fn comparing_while_listening_allows_only_one_decision() {
        Runtime::new().unwrap().block_on(async {
            let (tx, updates) = watch::channel(CheckState::Waiting);
            let (answer, mut rx) = mpsc::channel(1);
            let check = DeviceCheck {
                flow_id: String::new(),
                scanning: AtomicBool::new(false),
                comparing: AtomicBool::new(false),
                updates: Mutex::new(updates),
                answer,
            };
            tx.send_replace(CheckState::Compare {
                symbols: vec!["🐶".into(); 7],
                #[cfg(feature = "desktop")]
                descriptions: vec!["Dog".into(); 7],
            });
            assert!(matches!(
                check.next().await,
                Some(CheckState::Compare { .. })
            ));
            let mut listener = std::pin::pin!(check.next());
            assert!(
                tokio::time::timeout(Duration::from_millis(5), &mut listener)
                    .await
                    .is_err()
            );
            assert!(check.answer(CheckAnswer::Mismatch));
            assert!(matches!(
                rx.recv().await,
                Some(Input::Answer(CheckAnswer::Mismatch))
            ));
            assert!(!check.answer(CheckAnswer::Match));
        });
    }
}
