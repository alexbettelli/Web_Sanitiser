use std::net::IpAddr;
use std::num::{NonZeroU64, NonZeroUsize};

/// Limiti per il download di un documento remoto.
/// I campi omessi in `[remote]` mantengono i valori di `Default`. Un nome
/// sconosciuto fa fallire la lettura del TOML per segnalare eventuali refusi.
/// Serde rifiuta i valori negativi e, per i campi NonZero, anche lo zero.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemotePolicy {
    /// Tempo totale disponibile, inclusi DNS, connessioni, redirect e lettura.
    pub timeout_secs: NonZeroU64,
    /// Vale per ogni nuova connessione, sempre entro il tempo totale residuo.
    pub connect_timeout_secs: NonZeroU64,
    /// Zero impedisce di seguire i reindirizzamenti.
    pub max_redirects: usize,
    /// Byte del corpo finale, esclusi gli header e prima della sanitizzazione.
    pub max_response_bytes: NonZeroU64,
    /// Comprende la richiesta iniziale e quelle dovute ai reindirizzamenti.
    pub max_requests: NonZeroUsize,
}

/// Consente solo destinazioni pubbliche. Esclude anche le reti speciali
/// che non rientrano negli intervalli privati classici.
pub(crate) fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && !matches!(
                    ip.octets(),
                    [0 | 224..=255, ..] // rete locale, multicast e riservati
                        | [100, 64..=127, ..] // rete condivisa degli operatori
                        | [168, 63, 129, 16] // servizi interni Azure
                        | [192, 0, 0, _] // 192.0.0.0/24 riservata ai protocolli IETF
                        | [192, 88, 99, _] // 192.88.99.0/24 usata in passato dai relay 6to4
                        | [198, 18..=19, ..] // reti per benchmark
                )
        }
        IpAddr::V6(ip) => {
            // Solo unicast globale (2000::/3), senza reti speciali,
            // documentazione o tunnel 6to4. Esclude anche IPv4 mappati.
            let [first, second, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&first)
                && !matches!(
                    (first, second),
                    (0x2001, 0..=0x1ff | 0xdb8) // protocolli speciali e documentazione (2001:db8::/32)
                        | (0x2002, _) // tunnel 6to4
                        | (0x3fff, 0..=0xfff) // documentazione (3fff::/20)
                )
        }
    }
}

impl Default for RemotePolicy {
    fn default() -> Self {
        Self {
            timeout_secs: NonZeroU64::new(10).unwrap(),
            connect_timeout_secs: NonZeroU64::new(5).unwrap(),
            max_redirects: 5,
            max_response_bytes: NonZeroU64::new(10_000_000).unwrap(),
            max_requests: NonZeroUsize::new(20).unwrap(),
        }
    }
}
