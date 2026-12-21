//! FasTUBE relay worker.
//!
//! One Durable Object per room. The relay is a dumb authenticated pipe: it
//! validates the room key at join, tracks members and routes frames:
//! `cmd`/`ping`/`transfer` go to the host, `state`/`pong` go to their
//! targets, everything else the host sends is mirrored to the other
//! members. It stamps `from` onto guest commands and knows the room epoch.
//! Playback decisions live entirely in the members (the host).

use worker::*;

mod room;

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let path = req.path();
    let path = path.strip_prefix('/').unwrap_or(&path);
    match path {
        "healthz" => Response::ok("ok"),
        _ => {
            if let Some(room_id) = path.strip_prefix("ws/") {
                // room ids are opaque slugs: keep them alphanumeric with dashes
                if room_id.is_empty()
                    || room_id.len() > 64
                    || !room_id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    return Response::error("bad room id", 400);
                }
                if req.method() != Method::Get {
                    return Response::error("websocket rooms are GET only", 405);
                }
                let namespace = env.durable_object("ROOM")?;
                let stub = namespace.id_from_name(room_id)?.get_stub()?;
                return stub.fetch_with_request(req).await;
            }
            Response::error("not found", 404)
        }
    }
}
