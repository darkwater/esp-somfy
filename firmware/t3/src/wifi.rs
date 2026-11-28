//! Wi-Fi station with DHCP.
//!
//! Credentials are baked in at build time from the `WIFI_SSID` and `WIFI_PASSWORD` environment
//! variables (WPA2-Personal), so they never end up in the repo. They're optional at build time so
//! binaries without Wi-Fi (the sniffer) build without them; [`connect`] panics if they're missing.

use embassy_executor::Spawner;
use embassy_net::{Runner, Stack, StackResources};
use embassy_time::{Duration, Timer};
use esp_hal::{peripherals::WIFI, rng::Rng};
use esp_radio::wifi::{
    AuthenticationMethodConfig, Config, Interface, WifiController, sta::StationConfig,
};
use static_cell::StaticCell;

const ENV: &str = include_str!("../../../.env");

/// Max number of sockets open at the same time (DHCP uses one).
const SOCKETS: usize = 4;

/// Starts Wi-Fi, keeps it connected in the background, and returns once DHCP gave us an address.
pub async fn connect(spawner: Spawner, wifi: WIFI<'static>) -> Stack<'static> {
    let mut ssid = None;
    let mut password = None;
    for line in ENV.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "WIFI_SSID" => ssid = Some(value),
            "WIFI_PASS" => password = Some(value),
            _ => {}
        }
    }

    let ssid = ssid.expect("WIFI_SSID not set in .env");
    let password = password.expect("WIFI_PASS not set in .env");

    let mut controller = WifiController::new(wifi, Default::default()).expect("wifi init");
    let station = StationConfig::default()
        .with_ssid(ssid.try_into().expect("WIFI_SSID too long"))
        .with_authentication(AuthenticationMethodConfig::Wpa2Personal(
            password.try_into().expect("WIFI_PASSWORD too long"),
        ));

    controller
        .set_config(&Config::Station(station))
        .expect("wifi config");

    static RESOURCES: StaticCell<StackResources<SOCKETS>> = StaticCell::new();
    let seed = u64::from(Rng::new().random()) << 32 | u64::from(Rng::new().random());
    let (stack, runner) = embassy_net::new(
        Interface::station(),
        embassy_net::Config::dhcpv4(Default::default()),
        RESOURCES.init(StackResources::new()),
        seed,
    );

    spawner.spawn(keep_connected(controller).expect("spawn keep_connected"));
    spawner.spawn(run_network(runner).expect("spawn run_network"));

    log::info!("Wi-Fi: connecting to {ssid}");
    stack.wait_config_up().await;
    if let Some(config) = stack.config_v4() {
        log::info!("Wi-Fi: got address {}", config.address);
    }
    stack
}

/// Connects, and reconnects whenever the connection drops.
#[embassy_executor::task]
async fn keep_connected(mut controller: WifiController<'static>) -> ! {
    loop {
        match controller.connect_async().await {
            Ok(_) => {
                log::info!("Wi-Fi: connected");
                let _ = controller.wait_for_disconnect_async().await;
                log::warn!("Wi-Fi: disconnected");
            }
            Err(e) => {
                log::warn!("Wi-Fi: connecting failed: {e:?}");
                Timer::after(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Runs the network stack (embassy-net needs this polled continuously).
#[embassy_executor::task]
async fn run_network(mut runner: Runner<'static, Interface>) -> ! {
    runner.run().await
}
