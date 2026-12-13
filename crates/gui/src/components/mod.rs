mod card;
mod connect_card;
mod host_card;
mod identity_card;
mod update_notice;
pub mod widgets;

pub use card::{Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle};
pub use connect_card::{ConnectCard, ConnectCardEvent};
pub use host_card::HostCard;
pub use identity_card::{Identity, IdentityCard};
pub use update_notice::UpdateNotice;

pub const MAX_WIDTH: f32 = 480.;
pub const PADDING: f32 = 20.;
