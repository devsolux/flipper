fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("espidf") {
        embuild::espidf::sysenv::output();
        // `src/tunnel/client.rs` takes the place of this function to refuse redirects.
        println!("cargo::rustc-link-arg-bins=-Wl,--wrap=esp_transport_connect");
    }
    println!("cargo::rustc-check-cfg=cfg(esp_idf_lwip_ipv6)");
    println!("cargo::rustc-check-cfg=cfg(esp_idf_comp_mdns_enabled)");
    println!("cargo::rustc-check-cfg=cfg(esp_idf_comp_espressif__mdns_enabled)");
    println!("cargo::rustc-check-cfg=cfg(esp_idf_comp_espressif__esp_websocket_client_enabled)");
}
