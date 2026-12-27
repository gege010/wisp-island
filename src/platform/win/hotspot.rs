//! Offline transfer: a Wi-Fi Direct "legacy" access point hosted by this PC,
//! so a phone can join it like a normal Wi-Fi network without any router.

use windows::Devices::WiFiDirect::WiFiDirectAdvertisementPublisher;
use windows::Security::Credentials::PasswordCredential;
use windows::core::HSTRING;

pub struct Hotspot {
    publisher: WiFiDirectAdvertisementPublisher,
    pub ssid: String,
    pub pass: String,
}

/// The PC's address on its own Wi-Fi Direct network.
pub const HOST_IP: std::net::Ipv4Addr = std::net::Ipv4Addr::new(192, 168, 137, 1);

impl Hotspot {
    pub fn start() -> Result<Self, String> {
        let key = crate::transfer::random_key(4);
        let ssid = format!("DIRECT-Wisp-{}", &key[..4].to_ascii_uppercase());
        let pass = crate::transfer::random_key(5);
        let run = || -> windows::core::Result<WiFiDirectAdvertisementPublisher> {
            let publisher = WiFiDirectAdvertisementPublisher::new()?;
            let adv = publisher.Advertisement()?;
            adv.SetIsAutonomousGroupOwnerEnabled(true)?;
            let legacy = adv.LegacySettings()?;
            legacy.SetIsEnabled(true)?;
            legacy.SetSsid(&HSTRING::from(ssid.as_str()))?;
            let cred = PasswordCredential::new()?;
            cred.SetPassword(&HSTRING::from(pass.as_str()))?;
            legacy.SetPassphrase(&cred)?;
            publisher.Start()?;
            Ok(publisher)
        };
        let publisher = run().map_err(|_| "This PC's Wi-Fi adapter cannot host an offline network".to_string())?;
        Ok(Self { publisher, ssid, pass })
    }
}

impl Drop for Hotspot {
    fn drop(&mut self) {
        let _ = self.publisher.Stop();
    }
}
