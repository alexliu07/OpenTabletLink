use crate::proto::otl::tablet_link_service_server::{
    TabletLinkService, TabletLinkServiceServer,
};
use crate::proto::otl::{
    AbsoluteMouseEvent, HandshakeRequest, HandshakeResponse, KeyboardEvent, LinkQuality,
    MouseEvent, ObserveLinkQualityRequest, ObserveServerInfoRequest, OperatingSystem, PairRequest,
    PairResponse, PenEvent, ServerInfo, StreamAck, TouchEvent,
};
use crate::state::{
    ConnectedClient, PenSampleEvent, ServerState, LAN_PORT, PROTOCOL_VERSION, USB_LOOPBACK_PORT,
};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::{Stream, StreamExt};
use tonic::metadata::MetadataMap;
use tonic::transport::{Identity, Server, ServerTlsConfig};
use tonic::{Request, Response, Status, Streaming};

#[derive(Clone)]
pub struct TabletLinkServiceImpl {
    state: Arc<ServerState>,
    require_hmac: bool,
}

impl TabletLinkServiceImpl {
    pub fn new(state: Arc<ServerState>, require_hmac: bool) -> Self {
        Self {
            state,
            require_hmac,
        }
    }

    fn verify_auth(&self, meta: &MetadataMap) -> Result<String, Status> {
        if !self.require_hmac {
            // USB loopback listener (127.0.0.1:57112) still identifies the client if present
            let cid = header_str(meta, "x-vt-client-id").unwrap_or_else(|| "usb-client".into());
            return Ok(cid);
        }

        let auth_ver = header_str(meta, "x-vt-auth-version")
            .ok_or_else(|| Status::unauthenticated("Missing x-vt-auth-version"))?;
        let client_id = header_str(meta, "x-vt-client-id")
            .ok_or_else(|| Status::unauthenticated("Missing x-vt-client-id"))?;
        let server_id = header_str(meta, "x-vt-server-id")
            .ok_or_else(|| Status::unauthenticated("Missing x-vt-server-id"))?;
        let conn_id = header_str(meta, "x-vt-connection-id")
            .ok_or_else(|| Status::unauthenticated("Missing x-vt-connection-id"))?;
        let proof = header_str(meta, "x-vt-proof")
            .ok_or_else(|| Status::unauthenticated("Missing x-vt-proof"))?;

        self.state
            .security
            .verify_hmac_headers(&auth_ver, &client_id, &server_id, &conn_id, &proof)
            .map_err(Status::unauthenticated)?;

        Ok(client_id)
    }
}

fn header_str(meta: &MetadataMap, key: &str) -> Option<String> {
    meta.get(key)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

#[tonic::async_trait]
impl TabletLinkService for TabletLinkServiceImpl {
    async fn pair(&self, request: Request<PairRequest>) -> Result<Response<PairResponse>, Status> {
        let req = request.into_inner();
        match self
            .state
            .security
            .complete_pairing(&req.client_id, &req.client_name, &req.pairing_token)
        {
            Ok(device) => Ok(Response::new(PairResponse {
                accepted: true,
                error_code: "PAIR_OK".into(),
                error_message: String::new(),
                server_id: self.state.security.server_id(),
                server_name: self.state.server_name.clone(),
                shared_secret: device.shared_secret,
            })),
            Err((code, msg)) => Ok(Response::new(PairResponse {
                accepted: false,
                error_code: code.into(),
                error_message: msg,
                server_id: self.state.security.server_id(),
                server_name: self.state.server_name.clone(),
                shared_secret: String::new(),
            })),
        }
    }

    async fn handshake(
        &self,
        request: Request<HandshakeRequest>,
    ) -> Result<Response<HandshakeResponse>, Status> {
        let peer_addr = request
            .remote_addr()
            .map(|a| a.to_string())
            .unwrap_or_else(|| "unknown".into());
        let _authed_cid = self.verify_auth(request.metadata())?;
        let req = request.into_inner();

        self.state.security.touch_client_connected(&req.client_id);
        let transport_mode = if !self.require_hmac || req.transport_mode == "usb" {
            "usb".to_string()
        } else {
            "wifi".to_string()
        };

        *self.state.connected_client.write() = Some(ConnectedClient {
            client_id: req.client_id.clone(),
            client_name: req.client_name.clone(),
            transport_mode: transport_mode.clone(),
            peer_addr: peer_addr.clone(),
        });
        self.state.on_tablet_connected_changed(true);

        tracing::info!(
            client_id = %req.client_id,
            client_name = %req.client_name,
            transport = %transport_mode,
            peer = %peer_addr,
            "grpc: protocol negotiated"
        );

        let caps = self.state.injector.capabilities();
        Ok(Response::new(HandshakeResponse {
            ok: true,
            negotiated_protocol_version: PROTOCOL_VERSION.min(req.protocol_version.max(1)),
            server_id: self.state.security.server_id(),
            server_name: self.state.server_name.clone(),
            server_version: env!("CARGO_PKG_VERSION").into(),
            os: OperatingSystem::OsWindows as i32,
            gaming_mode_supported: true,
            subpixel_pen_supported: caps.subpixel_available,
            error_message: String::new(),
        }))
    }

    type ObserveServerInfoStream =
        Pin<Box<dyn Stream<Item = Result<ServerInfo, Status>> + Send + 'static>>;

    async fn observe_server_info(
        &self,
        request: Request<ObserveServerInfoRequest>,
    ) -> Result<Response<Self::ObserveServerInfoStream>, Status> {
        self.verify_auth(request.metadata())?;
        let initial = self.state.build_server_info_proto();
        let mut rx = self.state.server_info_tx.subscribe();
        let (tx, out_rx) = mpsc::channel(16);

        tokio::spawn(async move {
            if tx.send(Ok(initial)).await.is_err() {
                return;
            }
            while let Ok(update) = rx.recv().await {
                if tx.send(Ok(update)).await.is_err() {
                    break;
                }
            }
        });

        Ok(Response::new(Box::pin(ReceiverStream::new(out_rx))))
    }

    type ObserveLinkQualityStream =
        Pin<Box<dyn Stream<Item = Result<LinkQuality, Status>> + Send + 'static>>;

    async fn observe_link_quality(
        &self,
        request: Request<ObserveLinkQualityRequest>,
    ) -> Result<Response<Self::ObserveLinkQualityStream>, Status> {
        self.verify_auth(request.metadata())?;
        let state = self.state.clone();
        let (tx, out_rx) = mpsc::channel(16);

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_millis(500));
            loop {
                ticker.tick().await;
                let transport = state
                    .connected_client
                    .read()
                    .as_ref()
                    .map(|c| c.transport_mode.clone())
                    .unwrap_or_else(|| "wifi".into());
                let (proto, _) = state.metrics.snapshot(&transport);
                let _ = state.link_quality_tx.send(proto.clone());
                if tx.send(Ok(proto)).await.is_err() {
                    break;
                }
            }
        });

        Ok(Response::new(Box::pin(ReceiverStream::new(out_rx))))
    }

    async fn stream_pen_events(
        &self,
        request: Request<Streaming<PenEvent>>,
    ) -> Result<Response<StreamAck>, Status> {
        let client_id = self.verify_auth(request.metadata())?;
        tracing::info!(client_id = %client_id, "grpc: stream open (pen)");
        self.state.on_tablet_connected_changed(true);
        self.state.injector.on_pen_stream_started();
        let mut stream = request.into_inner();
        let mut count = 0u64;

        while let Some(ev) = stream.next().await {
            let ev = ev?;
            count += 1;
            self.state.metrics.record_event();
            self.state.injector.inject_pen(&ev);
            let _ = self.state.pen_sample_tx.send(PenSampleEvent {
                x: ev.x,
                y: ev.y,
                pressure: ev.pressure,
                tilt_x: ev.tilt_x,
                tilt_y: ev.tilt_y,
                tip_down: ev.tip_down,
                in_range: ev.in_range,
                barrel: ev.barrel_button,
                eraser: ev.eraser,
                mode: "pen".into(),
            });
        }

        // Release pen cleanly on stream close
        self.state.injector.release_pen();
        tracing::info!(client_id = %client_id, count, "grpc: stream close (pen)");
        Ok(Response::new(StreamAck {
            events_received: count,
            message: "ok".into(),
        }))
    }

    async fn stream_absolute_mouse_events(
        &self,
        request: Request<Streaming<AbsoluteMouseEvent>>,
    ) -> Result<Response<StreamAck>, Status> {
        let client_id = self.verify_auth(request.metadata())?;
        tracing::info!(client_id = %client_id, "grpc: stream open (osu! absolute mouse)");
        let mut stream = request.into_inner();
        let mut count = 0u64;

        while let Some(ev) = stream.next().await {
            let ev = ev?;
            count += 1;
            self.state.metrics.record_event();
            self.state.injector.inject_absolute_mouse(&ev);
            let _ = self.state.pen_sample_tx.send(PenSampleEvent {
                x: ev.x,
                y: ev.y,
                pressure: if (ev.buttons & 1) != 0 { 1.0 } else { 0.0 },
                tilt_x: 0.0,
                tilt_y: 0.0,
                tip_down: (ev.buttons & 1) != 0,
                in_range: true,
                barrel: (ev.buttons & 2) != 0,
                eraser: false,
                mode: "osu_abs".into(),
            });
        }

        tracing::info!(client_id = %client_id, count, "grpc: stream close (osu! absolute mouse)");
        Ok(Response::new(StreamAck {
            events_received: count,
            message: "ok".into(),
        }))
    }

    async fn stream_mouse_events(
        &self,
        request: Request<Streaming<MouseEvent>>,
    ) -> Result<Response<StreamAck>, Status> {
        let _cid = self.verify_auth(request.metadata())?;
        let mut stream = request.into_inner();
        let mut count = 0u64;
        while let Some(ev) = stream.next().await {
            let ev = ev?;
            count += 1;
            self.state.metrics.record_event();
            self.state.injector.inject_relative_mouse(&ev);
        }
        Ok(Response::new(StreamAck {
            events_received: count,
            message: "ok".into(),
        }))
    }

    async fn stream_touch_events(
        &self,
        request: Request<Streaming<TouchEvent>>,
    ) -> Result<Response<StreamAck>, Status> {
        let _cid = self.verify_auth(request.metadata())?;
        let mut stream = request.into_inner();
        let mut count = 0u64;
        while let Some(ev) = stream.next().await {
            let ev = ev?;
            count += 1;
            self.state.metrics.record_event();
            self.state.injector.inject_touch_gesture(&ev);
        }
        Ok(Response::new(StreamAck {
            events_received: count,
            message: "ok".into(),
        }))
    }

    async fn stream_keyboard_events(
        &self,
        request: Request<Streaming<KeyboardEvent>>,
    ) -> Result<Response<StreamAck>, Status> {
        let _cid = self.verify_auth(request.metadata())?;
        let mut stream = request.into_inner();
        let mut count = 0u64;
        while let Some(ev) = stream.next().await {
            let ev = ev?;
            count += 1;
            self.state.injector.inject_keyboard(&ev);
        }
        Ok(Response::new(StreamAck {
            events_received: count,
            message: "ok".into(),
        }))
    }
}

pub fn spawn_dual_grpc_servers(state: Arc<ServerState>) {
    let lan_state = state.clone();
    let usb_state = state.clone();

    // 1. LAN TLS + HMAC gRPC server on 0.0.0.0:57111
    tokio::spawn(async move {
        let (cert_pem, key_pem) = lan_state.security.tls_pem();
        let identity = Identity::from_pem(cert_pem, key_pem);
        let tls = ServerTlsConfig::new().identity(identity);
        let addr: SocketAddr = ([0, 0, 0, 0], LAN_PORT).into();

        tracing::info!(%addr, "gRPC server starting (LAN TLS + HMAC)");
        let svc = TabletLinkServiceImpl::new(lan_state.clone(), true);

        let res = Server::builder()
            .tcp_nodelay(true)
            .tls_config(tls)
            .map_err(|e| e.to_string())
            .and_then(|mut b| {
                *lan_state.server_running.write() = true;
                *lan_state.server_error.write() = None;
                Ok(b.add_service(TabletLinkServiceServer::new(svc)))
            });

        match res {
            Ok(router) => {
                if let Err(e) = router.serve(addr).await {
                    tracing::error!(error = %e, "LAN gRPC server failed");
                    *lan_state.server_running.write() = false;
                    *lan_state.server_error.write() = Some(format!(
                        "Port {LAN_PORT} failed to bind/serve: {e}. Check if another app uses port {LAN_PORT}."
                    ));
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "LAN TLS config failed");
                *lan_state.server_running.write() = false;
                *lan_state.server_error.write() = Some(e);
            }
        }
    });

    // 2. USB loopback gRPC server on 127.0.0.1:57112 (paired with `adb reverse tcp:57112 tcp:57112`)
    tokio::spawn(async move {
        let addr: SocketAddr = ([127, 0, 0, 1], USB_LOOPBACK_PORT).into();
        tracing::info!(%addr, "gRPC server starting (USB loopback)");
        let svc = TabletLinkServiceImpl::new(usb_state.clone(), false);
        if let Err(e) = Server::builder()
            .tcp_nodelay(true)
            .add_service(TabletLinkServiceServer::new(svc))
            .serve(addr)
            .await
        {
            tracing::warn!(error = %e, "USB loopback gRPC server failed");
        }
    });
}
