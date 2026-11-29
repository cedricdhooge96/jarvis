//! The `ports` frame: which ports accept a TCP connect on `127.0.0.1` (the dev server's
//! "nothing listens" check, D19).

use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::task::JoinSet;

/// How long one connect may take.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);

/// The ports of `ports` that accepted a connect within [`CONNECT_TIMEOUT`], in their order;
/// every connect runs at once.
pub(crate) async fn listening(ports: &[u16]) -> Vec<u16> {
    let mut connects = JoinSet::new();
    for (at, &port) in ports.iter().enumerate() {
        connects.spawn(async move {
            let connect = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
            let accepted = matches!(
                tokio::time::timeout(CONNECT_TIMEOUT, connect).await,
                Ok(Ok(_))
            );
            (at, accepted)
        });
    }
    let mut accepted = vec![false; ports.len()];
    while let Some(joined) = connects.join_next().await {
        if let Ok((at, true)) = joined {
            accepted[at] = true;
        }
    }
    ports
        .iter()
        .zip(accepted)
        .filter_map(|(&port, accepted)| accepted.then_some(port))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::listening;

    #[tokio::test]
    async fn a_port_named_twice_is_listed_twice_and_none_is_empty() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().port();
        assert_eq!(listening(&[open, open]).await, [open, open]);
        assert_eq!(listening(&[]).await, Vec::<u16>::new());
    }
}
