//! Session-scoped shared editor. The host orders edits, both peers reconstruct
//! them locally. Neither a draft nor its intermediate board enters the game log.
use super::*;
use icewing_core::action::{MAX_UNDO, POSE_LIMIT};
use icewing_core::geometry::{FULL_TURN, Pose};
use icewing_core::manual::{MAX_ROWS, ManualOp, ManualRow, preview, report, reversible};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManualCommand {
    Start,
    Revert(u64),
    Pass,
    Request,
    Push(ManualOp),
    Remove(usize),
    Replace(usize, ManualOp),
    Move(usize, usize),
    Undo,
    Redo,
    Review,
    Accept,
    Back,
    Discard,
    Drag(Option<(ObjectId, Pose)>),
}

impl ManualCommand {
    fn opens(self) -> bool {
        matches!(self, Self::Start | Self::Revert(_))
    }

    fn placement(self) -> bool {
        let (Self::Push(op) | Self::Replace(_, op)) = self else {
            return false;
        };
        matches!(
            op,
            ManualOp::SetPose { .. }
                | ManualOp::SetObstaclePose { .. }
                | ManualOp::SetObjectivePose { .. }
                | ManualOp::SetDevicePose { .. }
                | ManualOp::AddDevice { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct List {
    rows: Vec<ManualRow>,
    row_ids: Vec<u64>,
    edited_by: Vec<PlayerId>,
}

/// Read-only view for the clients. Template destinations never enter preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManualDraft {
    pub editor: PlayerId,
    pub requested: bool,
    pub rows: Vec<ManualRow>,
    pub row_ids: Vec<u64>,
    pub edited_by: Vec<PlayerId>,
    pub revision: u64,
    pub review: bool,
    pub accepted: [bool; 2],
    pub revert: Option<u64>,
    pub drag: Option<(ObjectId, Pose)>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub preview: GameState,
    /// Zero-based index of the first invalid row, after e.g. removing its target.
    pub issue: Option<(usize, String)>,
    author: PlayerId,
    id: [u8; 16],
    base: Digest,
    result: Option<Digest>,
    undo: VecDeque<List>,
    redo: Vec<List>,
}

fn digest(value: &impl Serialize) -> Digest {
    Sha256::digest(postcard::to_allocvec(value).expect("manual wire types serialize")).into()
}

pub(super) fn is_batch(action: &Action) -> bool {
    matches!(
        action,
        Action::ManualBatch { .. } | Action::ManualRevert { .. }
    )
}

const STALE: &str = "The shared list has changed. Check the latest version.";
const BUSY: &str = "Waiting for the other player to receive the change.";
const DENIED: &str = "Only the current editor can change the list.";
const NO_DRAFT: &str = "There is no shared list.";
const REVIEW: &str = "Return to editing to change the list.";
const INVALID: &str = "The selected row no longer exists.";

impl ManualDraft {
    /// Distinguish two drafts opened at the same board position.
    pub fn id(&self) -> [u8; 16] {
        self.id
    }

    fn open(
        state: &GameState,
        author: PlayerId,
        stamp: Stamp,
        cmd: ManualCommand,
    ) -> Result<Self, String> {
        let mut d = Self {
            author,
            editor: author,
            id: stamp.id,
            base: stamp.digest,
            revision: 1,
            requested: false,
            rows: vec![],
            row_ids: vec![],
            edited_by: vec![],
            review: false,
            accepted: [false; 2],
            revert: None,
            drag: None,
            result: None,
            can_undo: false,
            can_redo: false,
            preview: state.clone(),
            issue: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
        };
        if let ManualCommand::Revert(seq) = cmd {
            let (_, rows) = reversible(state)
                .filter(|(of, _)| *of == seq)
                .ok_or("Later play prevents an exact reversal. Start a new correction.")?;
            d.row_ids = (1..=rows.len() as u64).collect();
            d.edited_by = rows.iter().map(|r| r.player).collect();
            d.rows = rows;
            d.revert = Some(seq);
            d.begin_review(state)?;
        }
        Ok(d)
    }

    fn action(&self) -> Action {
        match self.revert {
            Some(of_seq) => Action::ManualRevert { of_seq },
            None => Action::ManualBatch {
                rows: self.rows.clone(),
            },
        }
    }

    fn stamp(&self) -> Stamp {
        Stamp {
            id: self.id,
            revision: self.revision,
            digest: digest(&(
                self.base,
                self.author,
                self.editor,
                &self.rows,
                &self.row_ids,
                &self.edited_by,
                self.revert,
                self.result,
            )),
        }
    }

    // Compute the exact post-entry state on a copy. The digest stays fixed for
    // this review even when the real log subsequently gains chat messages.
    fn begin_review(&mut self, state: &GameState) -> Result<(), String> {
        if self.rows.is_empty() {
            return Err("Add a change before requesting approval.".into());
        }
        if let Some((i, error)) = &self.issue {
            return Err(format!("Change {}: {error}", i + 1));
        }
        if self.drag.is_some() {
            return Err("Finish placing the ship first.".into());
        }
        let mut next = state.clone();
        let action = self.action();
        validate_live(state, self.author, &action).map_err(|e| e.to_string())?;
        let (entry, _) = execute(&mut next, self.author, action).map_err(|e| e.to_string())?;
        next.validate().map_err(|e| e.to_string())?;
        self.result = Some(entry.hash_after);
        self.preview = if self.revert.is_some() {
            next
        } else {
            report(state, &self.rows).map_err(|e| e.to_string())?
        };
        self.review = true;
        self.accepted = [false; 2];
        Ok(())
    }

    fn edit(
        &mut self,
        state: &GameState,
        player: PlayerId,
        cmd: ManualCommand,
    ) -> Result<(), String> {
        use ManualCommand::*;
        let me = usize::from(player.index());
        match cmd {
            Accept if self.review && !self.accepted[me] => {
                self.accepted[me] = true;
                return Ok(());
            }
            Back if self.review && self.revert.is_none() => {
                self.preview = preview(state, &self.rows).map_err(|e| e.to_string())?;
                self.accepted = [false; 2];
                self.review = false;
                self.result = None;
            }
            _ if self.review => return Err(REVIEW.into()),
            Request if player != self.editor => {
                self.requested = true;
                return Ok(());
            }
            _ if player != self.editor => return Err(DENIED.into()),
            Pass => {
                self.editor = player.opponent();
                self.requested = false;
            }
            Review => self.begin_review(state)?,
            Push(_) | Remove(_) | Replace(_, _) | Move(_, _) | Undo | Redo => {
                self.edit_list(state, player, cmd)?;
            }
            _ => return Err(STALE.into()),
        }
        self.revision += 1;
        self.drag = None;
        Ok(())
    }

    fn edit_list(
        &mut self,
        state: &GameState,
        player: PlayerId,
        cmd: ManualCommand,
    ) -> Result<(), String> {
        use ManualCommand::*;
        let old = List {
            rows: self.rows.clone(),
            edited_by: self.edited_by.clone(),
            row_ids: self.row_ids.clone(),
        };
        let mut list = old.clone();
        let n = list.rows.len();
        match cmd {
            Push(op) if n < MAX_ROWS => {
                list.rows.push(ManualRow { player, op });
                list.edited_by.push(player);
                list.row_ids.push(self.revision);
            }
            Push(_) => return Err(format!("A list can have up to {MAX_ROWS} changes.")),
            Remove(i) if i < n => {
                list.rows.remove(i);
                list.edited_by.remove(i);
                list.row_ids.remove(i);
            }
            Replace(i, op) if i < n => {
                list.rows[i].op = op;
                list.edited_by[i] = player;
            }
            Move(i, j) if i < n && j < n && i != j => {
                let row = list.rows.remove(i);
                let id = list.row_ids.remove(i);
                list.edited_by.remove(i);
                list.rows.insert(j, row);
                list.row_ids.insert(j, id);
                list.edited_by.insert(j, player);
            }
            Undo => list = self.undo.back().ok_or("Nothing to undo.")?.clone(),
            Redo => list = self.redo.last().ok_or("Nothing to redo.")?.clone(),
            _ => return Err(INVALID.into()),
        }
        let (view, issue) = if list.rows.is_empty() {
            (state.clone(), None)
        } else {
            match preview(state, &list.rows) {
                Ok(view) => (view, None),
                Err(err) if matches!(cmd, Push(_)) => return Err(err.to_string()),
                Err(ActionError::Manual { row, problem }) if row != 0 => {
                    let index = usize::from(row) - 1;
                    let view = preview(state, &list.rows[..index]).map_err(|e| e.to_string())?;
                    (view, Some((index, problem.to_string())))
                }
                Err(err) => return Err(err.to_string()),
            }
        };
        if cmd == Undo {
            self.undo.pop_back();
            self.redo.push(old);
        } else {
            if cmd == Redo {
                self.redo.pop();
            } else {
                self.redo.clear();
            }
            if self.undo.len() == MAX_UNDO {
                self.undo.pop_front();
            }
            self.undo.push_back(old);
        }
        self.can_undo = !self.undo.is_empty();
        self.can_redo = !self.redo.is_empty();
        self.rows = list.rows;
        self.edited_by = list.edited_by;
        self.row_ids = list.row_ids;
        self.preview = view;
        self.issue = issue;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    id: [u8; 16],
    revision: u64,
    digest: Digest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Change {
    stamp: Stamp,
    cmd: ManualCommand,
}

/// Opaque wire protocol. Use Session::manual_command for player operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualMessage(Wire);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Wire {
    Ask(Change),
    Step(PlayerId, Change),
    Ready(Stamp),
    Declined(Change, String),
    Place(Change),
    Placed(Change),
    Drag {
        id: [u8; 16],
        revision: u64,
        number: u64,
        value: Option<(ObjectId, Pose)>,
    },
}

#[derive(Default)]
pub(super) struct Exchange {
    draft: Option<ManualDraft>,
    pub(super) cycle: [u8; 16],
    pending: Option<Change>,
    waiting: Option<Stamp>,
    error: Option<String>,
    last_drag: Option<Instant>,
    sent: u64,
    received: u64,
    receipt: Option<Receipt>,
}

impl Session {
    pub fn manual(&self) -> Option<&ManualDraft> {
        self.manual.draft.as_ref()
    }

    pub fn manual_pending(&self) -> bool {
        self.manual.pending.is_some() || self.manual.waiting.is_some()
    }

    pub fn manual_error(&mut self) -> Option<String> {
        self.manual.error.take()
    }

    pub(super) fn blocked_by_manual(&self, action: &Action) -> bool {
        is_batch(action) || (self.manual().is_some() && !matches!(action, Action::Chat { .. }))
    }

    pub(super) fn reset_manual_connection(&mut self) {
        self.phase_ready = [false; 2];
        self.manual = Exchange {
            receipt: self.manual.receipt.take(),
            ..Exchange::default()
        };
    }

    pub(super) fn finish_manual(&mut self) {
        self.phase_ready = [false; 2];
        self.manual.draft = None;
        self.manual.pending = None;
        self.manual.waiting = None;
        self.manual.last_drag = None;
    }

    pub(super) fn refresh_manual(&mut self) {
        if self.manual().is_some_and(|d| d.base != self.manual_base()) {
            self.finish_manual();
            self.forget_vote();
            self.manual.error = Some("The board changed. Manual control was cancelled.".into());
            return;
        }
        if let Some(d) = self.manual.draft.as_mut() {
            d.preview.chat.clone_from(&self.state.chat);
            d.preview.seq = self.state.seq.saturating_add(u64::from(!d.rows.is_empty()));
        }
    }

    fn send_manual(&self, msg: Wire) {
        if let Link::Live { conn } = self.link {
            self.net.send(NetCommand::SendOn {
                conn,
                frame: Frame::Manual(Box::new(ManualMessage(msg))),
            });
        }
    }

    // Exclude only the conversation and its sequence numbers. Even a change
    // made by an automatic effect must invalidate the review.
    fn manual_base(&self) -> Digest {
        let mut board = self.state.clone();
        board.seq = self.position_seq();
        board.chat.clear();
        digest(&(
            "icewing/manual/1",
            PROTO_VERSION,
            self.data.data_hash,
            state_hash(&board),
        ))
    }

    fn manual_opening(&self) -> Digest {
        digest(&(self.manual_base(), self.manual.cycle))
    }

    fn check_manual_capacity(&self, draft: &ManualDraft) -> Result<(), String> {
        // Snapshot includes the full log. Reserve space for its envelope,
        // SaveFile metadata, the next entry's seq, player and hash_after.
        let used =
            postcard::experimental::serialized_size(&(&self.base, &self.log, draft.action()))
                .map_err(|e| e.to_string())?;
        if used > crate::MAX_FRAME_LEN as usize - 256 {
            return Err("The changes would exceed the session history size limit.".into());
        }
        Ok(())
    }

    fn can_open_manual(&self) -> Result<(), String> {
        if !self.is_live_game() {
            return Err("Manual control requires a game with live rules.".into());
        }
        if self.manual().is_some() {
            return Err("Manual control is already open.".into());
        }
        if !self.state.squads_ready() {
            return Err("Wait for both squads to be revealed.".into());
        }
        if self.awaiting_support() {
            return Err("Agree on card support with the other player first.".into());
        }
        if !self.state.rolls.is_empty() {
            return Err("Finish the pending roll first.".into());
        }
        Ok(())
    }

    pub fn manual_command(&mut self, cmd: ManualCommand) -> Result<(), String> {
        if !self.is_live() || self.needed.is_some() {
            return Err("Both players must be connected.".into());
        }
        if self.manual_pending() && (self.me == PlayerId::Guest || cmd != ManualCommand::Discard) {
            return Err(BUSY.into());
        }
        if let ManualCommand::Drag(value) = cmd {
            return self.send_drag(value);
        }
        let stamp = if cmd.opens() {
            self.can_open_manual()?;
            if self
                .outbox
                .iter()
                .any(|(_, a)| !matches!(a, Action::Chat { .. }))
            {
                return Err("Wait for the pending actions to finish.".into());
            }
            Stamp {
                id: random_bytes(),
                revision: 0,
                digest: self.manual_opening(),
            }
        } else {
            self.manual().ok_or(NO_DRAFT)?.stamp()
        };
        let change = Change { stamp, cmd };
        if self.me == PlayerId::Guest {
            // Validate locally before requesting a step. Only the sequencer's
            // echo can publish it. No pending command is ever retransmitted.
            self.manual_next(self.me, change)?;
            if cmd == ManualCommand::Accept {
                self.write_vote()?;
            }
            self.manual.pending = Some(change);
            self.send_manual(Wire::Ask(change));
            return Ok(());
        }
        if cmd.placement() {
            self.manual_next(self.me, change)?;
            self.manual.pending = Some(change);
            self.send_manual(Wire::Place(change));
            return Ok(());
        }
        self.host_manual_step(self.me, change)
    }

    fn manual_next(&self, player: PlayerId, change: Change) -> Result<Option<ManualDraft>, String> {
        let Change { stamp, cmd } = change;
        if cmd.opens() {
            self.can_open_manual()?;
            if stamp.revision != 0
                || stamp.digest != self.manual_opening()
                || stamp.id == self.manual.cycle
            {
                return Err(STALE.into());
            }
            let current = Stamp {
                digest: self.manual_base(),
                ..stamp
            };
            let d = ManualDraft::open(&self.state, player, current, cmd)?;
            if d.review {
                self.check_manual_capacity(&d)?;
            }
            return Ok(Some(d));
        }
        let d = self.manual().ok_or(NO_DRAFT)?;
        if d.stamp() != stamp || d.base != self.manual_base() {
            return Err(STALE.into());
        }
        if cmd == ManualCommand::Discard || (cmd == ManualCommand::Back && d.revert.is_some()) {
            return Ok(None);
        }
        let mut next = d.clone();
        next.edit(&self.state, player, cmd)?;
        if next.review {
            self.check_manual_capacity(&next)?;
        }
        Ok(Some(next))
    }

    fn publish_manual_step(&mut self, change: Change, next: Option<ManualDraft>) {
        if change.cmd.opens() {
            self.phase_ready = [false; 2];
            self.manual.cycle = change.stamp.id;
            self.manual.error = None;
        }
        if matches!(change.cmd, ManualCommand::Discard | ManualCommand::Back) {
            self.forget_vote();
        }
        if let Some(d) = next {
            self.manual.draft = Some(d);
        } else {
            self.finish_manual();
        }
    }

    fn host_manual_step(&mut self, player: PlayerId, change: Change) -> Result<(), String> {
        let next = self.manual_next(player, change)?;
        if change.cmd == ManualCommand::Accept && player == self.me {
            self.write_vote()?;
        }
        // Exactly two distinct approvals for this immutable revision. Check the
        // final state before broadcasting the last vote. No ordinary command is
        // permitted to reach this path.
        let commit = if let Some(d) = next.as_ref().filter(|d| d.accepted == [true; 2]) {
            let action = d.action();
            self.validate_intent(d.author, &action)
                .map_err(|e| e.to_string())?;
            let mut state = self.state.clone();
            let pair = execute(&mut state, d.author, action).map_err(|e| e.to_string())?;
            state.validate().map_err(|e| e.to_string())?;
            Some((state, pair))
        } else {
            None
        };
        self.publish_manual_step(change, next);
        self.send_manual(Wire::Step(player, change));
        if change.cmd.opens() || change.cmd == ManualCommand::Review {
            self.manual.waiting = self.manual().map(ManualDraft::stamp);
        }
        if let Some((state, (entry, events))) = commit {
            self.finish_manual();
            self.state = state;
            self.host_commit(entry, events, None);
            self.forget_vote();
        }
        Ok(())
    }

    fn receive_guest_step(&mut self, player: PlayerId, change: Change) -> Result<(), String> {
        if change.cmd == ManualCommand::Accept
            && self.manual().is_some_and(|d| {
                d.stamp() == change.stamp && d.accepted[usize::from(player.index())]
            })
        {
            return Ok(());
        }
        if player == self.me && self.manual.pending != Some(change) {
            return Err("Unrequested manual change attributed to this player.".into());
        }
        let next = self.manual_next(player, change)?;
        if player == self.me {
            self.manual.pending = None;
        }
        self.publish_manual_step(change, next);
        if self.manual().is_some_and(|d| d.accepted == [true; 2]) {
            self.record_both_votes()?;
        }
        if change.cmd.opens() || change.cmd == ManualCommand::Review {
            let d = self.manual().ok_or(NO_DRAFT)?;
            self.send_manual(Wire::Ready(d.stamp()));
        }
        Ok(())
    }

    pub(super) fn receive_manual(&mut self, message: ManualMessage) {
        if !self.is_live() || self.needed.is_some() {
            return;
        }
        match (self.me, message.0) {
            (
                _,
                Wire::Drag {
                    id,
                    revision,
                    number,
                    value,
                },
            ) => {
                if number > self.manual.received
                    && let Some(d) = self.manual.draft.as_mut()
                    && (d.id, d.revision) == (id, revision)
                    && !d.review
                    && d.editor == self.me.opponent()
                    && valid_drag(d, value)
                {
                    self.manual.received = number;
                    d.drag = value;
                }
            }
            (PlayerId::Host, Wire::Ask(change)) => {
                let result = if self.manual_pending() && change.cmd != ManualCommand::Discard {
                    Err(BUSY.into())
                } else {
                    self.host_manual_step(PlayerId::Guest, change)
                };
                if let Err(reason) = result {
                    self.send_manual(Wire::Declined(change, reason));
                }
            }
            (PlayerId::Host, Wire::Ready(stamp)) => {
                if self.manual.waiting == Some(stamp) {
                    self.manual.waiting = None;
                } else if self
                    .manual
                    .waiting
                    .is_some_and(|w| w.id == stamp.id && w.revision == stamp.revision)
                {
                    self.reject_history("Shared list results disagree.".into());
                }
            }
            (PlayerId::Guest, Wire::Step(player, change)) => {
                if let Err(reason) = self.receive_guest_step(player, change) {
                    self.reject_history(format!("Manual edit rejected: {reason}"));
                }
            }
            (PlayerId::Guest, Wire::Declined(change, reason)) => {
                if self.manual.pending == Some(change) {
                    self.manual.pending = None;
                    self.manual.error = Some(reason.chars().take(512).collect());
                    if change.cmd == ManualCommand::Accept {
                        self.forget_vote();
                    }
                }
            }
            (PlayerId::Guest, Wire::Place(change)) if change.cmd.placement() => {
                if self.manual_next(PlayerId::Host, change).is_ok() {
                    self.send_manual(Wire::Placed(change));
                } else {
                    self.reject_history("Invalid manual placement.".into());
                }
            }
            (PlayerId::Host, Wire::Placed(change))
                if change.cmd.placement() && self.manual.pending == Some(change) =>
            {
                self.manual.pending = None;
                if let Err(reason) = self.host_manual_step(self.me, change) {
                    self.manual.error = Some(reason);
                }
            }
            _ => {}
        }
    }

    fn send_drag(&mut self, value: Option<(ObjectId, Pose)>) -> Result<(), String> {
        let Some(d) = self.manual.draft.as_mut() else {
            return Err(NO_DRAFT.into());
        };
        if d.editor != self.me || d.review || !valid_drag(d, value) {
            return Err(DENIED.into());
        }
        d.drag = value;
        let (id, revision) = (d.id, d.revision);
        let now = Instant::now();
        if value.is_some()
            && self
                .manual
                .last_drag
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(33))
        {
            return Ok(());
        }
        self.manual.last_drag = value.map(|_| now);
        self.manual.sent += 1;
        self.send_manual(Wire::Drag {
            id,
            revision,
            number: self.manual.sent,
            value,
        });
        Ok(())
    }

    pub(super) fn manual_commit_allowed(&self, entry: &LogEntry, ack: Option<u64>) -> bool {
        if !is_batch(&entry.action) {
            return !self.blocked_by_manual(&entry.action);
        }
        ack.is_none()
            && self.manual().is_some_and(|d| {
                d.review
                    && d.accepted == [true; 2]
                    && d.author == entry.actor
                    && d.action() == entry.action
                    && d.base == self.manual_base()
            })
    }

    pub(super) fn manual_overlap_conflict(&self, entry: &LogEntry) -> bool {
        if entry.seq > self.state.seq {
            return false;
        }
        let local = entry
            .seq
            .checked_sub(self.base.seq + 1)
            .and_then(|i| self.log.get(i as usize));
        (is_batch(&entry.action) || local.is_some_and(|e| is_batch(&e.action)))
            && local != Some(entry)
    }
}

fn valid_drag(d: &ManualDraft, value: Option<(ObjectId, Pose)>) -> bool {
    value.is_none_or(|(ship, p)| {
        d.preview.ship(ship).is_some()
            && p.x.unsigned_abs() <= POSE_LIMIT as u32
            && p.y.unsigned_abs() <= POSE_LIMIT as u32
            && (0..FULL_TURN).contains(&p.heading)
    })
}

// This local receipt is never sent. A vote alone is deliberately insufficient
// for silent recovery: the peer must have observed BOTH votes and computed the
// exact next log entry before losing the connection.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Receipt {
    game: GameId,
    data: Digest,
    me: PlayerId,
    peer: String,
    stamp: Stamp,
    entry: Option<Digest>,
}

impl Session {
    fn vote_path(&self) -> Option<PathBuf> {
        self.save_path
            .as_ref()
            .map(|p| p.with_extension("icemanual"))
    }

    pub(super) fn restore_manual_receipt(&mut self) {
        self.manual.receipt = self
            .vote_path()
            .and_then(|path| read(path).ok())
            .and_then(|b| postcard::from_bytes::<Option<Receipt>>(&b).ok().flatten());
    }

    fn set_vote(&mut self, vote: Option<Receipt>) -> Result<(), String> {
        if let Some(path) = self.vote_path() {
            let bytes = postcard::to_allocvec(&vote).expect("manual receipt");
            write_atomic(&path, &bytes)
                .map_err(|e| format!("Cannot save your manual approval: {e}"))?;
        }
        self.manual.receipt = vote;
        Ok(())
    }

    fn write_vote(&mut self) -> Result<(), String> {
        let d = self.manual().ok_or(NO_DRAFT)?;
        // A reversal can bring back the owner's hidden dial. Never approve a
        // position which that owner could not reveal after a restart.
        if d.preview.dials.iter().any(|(&id, dial)| {
            dial.owner == self.me
                && dial.revealed.is_none()
                && self.secrets.reveal_dial(&d.preview, id).is_none()
        }) {
            return Err(
                "Missing private dial. Restore this game's private data before approval.".into(),
            );
        }
        self.set_vote(Some(Receipt {
            game: self.state.game_id,
            data: self.data.data_hash,
            me: self.me,
            peer: self.peer().ok_or("Opponent disconnected.")?.id.clone(),
            stamp: d.stamp(),
            entry: None,
        }))
    }

    fn record_both_votes(&mut self) -> Result<(), String> {
        let d = self.manual().ok_or(NO_DRAFT)?;
        let mut vote = self
            .manual
            .receipt
            .clone()
            .filter(|v| v.stamp == d.stamp())
            .ok_or("Missing local approval.")?;
        let (entry, _) =
            execute(&mut self.state.clone(), d.author, d.action()).map_err(|e| e.to_string())?;
        vote.entry = Some(digest(&entry));
        if let Err(e) = self.set_vote(Some(vote)) {
            // The first vote is durable. If this extra receipt cannot be
            // stored, live delivery remains valid, recovery needs confirmation.
            self.manual.error = Some(e);
        }
        Ok(())
    }

    pub(super) fn forget_vote(&mut self) {
        if self.manual.receipt.is_some()
            && let Err(reason) = self.set_vote(None)
        {
            self.manual.receipt = None;
            self.manual.error = Some(reason);
        }
    }

    fn known_manual_entry(&self, save: &SaveFile, entry: &LogEntry) -> bool {
        self.manual.receipt.as_ref().is_some_and(|r| {
            r.me == self.me
                && r.game == save.snapshot.game_id
                && r.data == save.data_hash
                && self.peer().is_some_and(|p| p.id == r.peer)
                && r.entry == Some(digest(entry))
        })
    }

    fn manual_history<'a>(&self, save: &'a SaveFile) -> impl Iterator<Item = &'a LogEntry> {
        let prefix = if self.base == save.snapshot && self.data.data_hash == save.data_hash {
            self.log
                .iter()
                .zip(&save.log_since_snapshot)
                .take_while(|(a, b)| a == b)
                .count()
        } else {
            0
        };
        save.log_since_snapshot[prefix..]
            .iter()
            .filter(|e| is_batch(&e.action) && !self.known_manual_entry(save, e))
    }

    pub(super) fn unknown_manual_history(&self, save: &SaveFile) -> bool {
        self.manual_history(save).next().is_some()
    }

    /// Show these unknown entries before accepting the offered history. An
    /// empty list means the ordinary snapshot confirmation policy applies.
    pub fn manual_history_offer(&self) -> Vec<&LogEntry> {
        self.offer
            .as_ref()
            .map_or_else(Vec::new, |o| self.manual_history(&o.save).collect())
    }

    /// Validate the complete tail off the live board, also when the first
    /// unconfirmed manual entry is followed by other (possibly invalid) steps.
    pub(super) fn check_manual_tail(&mut self, conn: u64, entries: &[LogEntry]) -> bool {
        let mut save = self.save_file();
        for entry in entries {
            if entry.seq <= self.state.seq {
                let local = entry
                    .seq
                    .checked_sub(self.base.seq + 1)
                    .and_then(|i| self.log.get(i as usize));
                if local != Some(entry) {
                    self.reject_history("Conflicting manual history.".into());
                    return false;
                }
            } else {
                save.log_since_snapshot.push(entry.clone());
            }
        }
        let checked = if self.is_live_game() {
            save.checked_live_restore().and_then(|s| {
                if let Some(verifier) = &self.squad_verifier {
                    verifier.history(&save.log_since_snapshot)?;
                }
                Ok(s)
            })
        } else {
            save.checked_restore()
        };
        let state = match checked {
            Ok(state) => state,
            Err(error) => {
                self.reject_history(format!("Manual history rejected: {error}"));
                return false;
            }
        };
        if !self.unknown_manual_history(&save) {
            return true;
        }
        let (game_id, seq) = (state.game_id, state.seq);
        self.offer = Some(Offer { save, state });
        self.link = Link::Deciding { conn };
        self.emit(SessionEvent::SnapshotOffered { game_id, seq });
        false
    }
}
