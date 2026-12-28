pub mod client;
pub mod clock;
pub mod protocol;
pub mod synchronization;

pub use client::{
    RoomConnectOptions, RoomsClient, RoomsEventSlot, build_ws_url, build_ws_url_with_options,
    create_room, normalize_http_base, normalize_room_code, now_unix_ms, prewarm_server,
};
pub use clock::ClockEstimator;
pub use protocol::{
    MemberStatus, PROTOCOL_VERSION, RoomChatMessage, RoomClientEnvelope, RoomCommand, RoomEvent,
    RoomMember, RoomPlaybackState, RoomReaction, RoomServerEnvelope, RoomSettings, RoomState,
    RoomTrack,
};
pub use synchronization::{
    DEFAULT_DRIFT_COOLDOWN_MS, DEFAULT_DRIFT_THRESHOLD_MS, DriftController, DriftDecision,
    expected_room_position_ms, should_correct_drift,
};
