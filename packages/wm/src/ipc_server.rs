use std::{iter, net::SocketAddr, time::Duration};

use anyhow::{bail, Context};
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use tokio::{
  net::{TcpListener, TcpStream},
  sync::mpsc,
  task,
};
use tokio_tungstenite::{accept_async, tungstenite::Message};
use tracing::{info, warn};
use uuid::Uuid;
use wm_common::{
  AppCommand, AppMetadataData, BindingModesData, ClientResponseData,
  ClientResponseMessage, CommandData, EventSubscribeData,
  EventSubscriptionMessage, FocusedData, MonitorsData, QueryCommand,
  ServerMessage, SubscribableEvent, TilingDirectionData, WindowsData,
  WmEvent, WorkspacesData, DEFAULT_IPC_PORT,
};

use crate::{
  traits::{CommonGetters, TilingDirectionGetters},
  user_config::UserConfig,
  wm::WindowManager,
};

/// IPC message, with the channel to answer its client on.
pub type IpcMessage = (String, mpsc::UnboundedSender<Message>);

/// How long to wait before accepting connections again after failing to.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

pub struct IpcServer {
  abort_handle: task::AbortHandle,
  pub message_rx: mpsc::UnboundedReceiver<IpcMessage>,
  subscriptions: Subscriptions,
}

/// Clients' subscriptions to WM events.
#[derive(Default)]
struct Subscriptions(Vec<Subscription>);

struct Subscription {
  id: Uuid,
  events: Vec<SubscribableEvent>,

  /// Closed once its client disconnects.
  response_tx: mpsc::UnboundedSender<Message>,
}

impl Subscriptions {
  fn add(
    &mut self,
    events: Vec<SubscribableEvent>,
    response_tx: mpsc::UnboundedSender<Message>,
  ) -> Uuid {
    let id = Uuid::new_v4();
    self.0.push(Subscription {
      id,
      events,
      response_tx,
    });
    id
  }

  fn remove(&mut self, id: Uuid) {
    self.0.retain(|subscription| subscription.id != id);
  }

  /// Sends `event` to the clients subscribed to it, forgetting those that
  /// disconnected.
  fn send(
    &mut self,
    event_type: &SubscribableEvent,
    event: &WmEvent,
  ) -> anyhow::Result<()> {
    self
      .0
      .retain(|subscription| !subscription.response_tx.is_closed());

    for subscription in &self.0 {
      if subscription.events.contains(event_type)
        || subscription.events.contains(&SubscribableEvent::All)
      {
        let message = IpcServer::to_event_subscription_msg(
          subscription.id,
          event.clone(),
        )?;

        // Fails only if the client disconnected since.
        let _ = subscription.response_tx.send(message);
      }
    }

    Ok(())
  }
}

impl IpcServer {
  pub async fn start() -> anyhow::Result<Self> {
    let (message_tx, message_rx) = mpsc::unbounded_channel();

    let server_addr = format!("127.0.0.1:{DEFAULT_IPC_PORT}");
    let server = TcpListener::bind(server_addr.clone()).await?;
    info!("IPC server started on: '{}'.", server_addr);

    let task = task::spawn(async move {
      loop {
        // Fails for a client that is gone by now, or while the system is
        // short of resources, neither of which ends the server.
        let (stream, addr) = match server.accept().await {
          Ok(connection) => connection,
          Err(err) => {
            warn!("Failed to accept an IPC connection: {err}");
            tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
            continue;
          }
        };

        let message_tx = message_tx.clone();

        task::spawn(async move {
          if let Err(err) =
            Self::handle_connection(stream, addr, message_tx).await
          {
            warn!("Error handling connection: {}", err);
          }
        });
      }
    });

    Ok(Self {
      abort_handle: task.abort_handle(),
      message_rx,
      subscriptions: Subscriptions::default(),
    })
  }

  async fn handle_connection(
    stream: TcpStream,
    addr: SocketAddr,
    message_tx: mpsc::UnboundedSender<IpcMessage>,
  ) -> anyhow::Result<()> {
    info!("Incoming IPC connection from: {}.", addr);

    let ws_stream = accept_async(stream)
      .await
      .context("Error during websocket handshake.")?;

    let (mut outgoing, mut incoming) = ws_stream.split();
    let (response_tx, mut response_rx) = mpsc::unbounded_channel();

    let res = async {
      loop {
        tokio::select! {
          Some(response) = response_rx.recv() => {
            outgoing.send(response).await?;
          }
          message = incoming.next() => {
            match message {
              Some(Ok(message)) => {
                if message.is_text() || message.is_binary() {
                  message_tx.send((
                    message.to_text()?.to_string(),
                    response_tx.clone(),
                  ))?;
                }
              }
              Some(Err(err)) => bail!("WebSocket error: {}", err),
              None => {
                // WebSocket connection closed.
                break Ok(());
              },
            }
          }
        }
      }
    }
    .await;

    info!("IPC disconnection from: {}.", addr);

    res
  }

  pub fn process_message(
    &mut self,
    message: String,
    response_tx: &mpsc::UnboundedSender<Message>,
    wm: &mut WindowManager,
    config: &mut UserConfig,
  ) -> anyhow::Result<()> {
    let app_command = AppCommand::try_parse_from(
      iter::once("").chain(message.split_whitespace()),
    );

    let response_data =
      app_command
        .map_err(anyhow::Error::msg)
        .and_then(|app_command| {
          self.handle_app_command(app_command, response_tx, wm, config)
        });

    // Respond to the client with the result of the command.
    response_tx
      .send(Self::to_client_response_msg(message, response_data)?)
      .map_err(|err| {
        anyhow::anyhow!("Failed to send response: {}", err)
      })?;

    Ok(())
  }

  #[allow(clippy::too_many_lines)]
  fn handle_app_command(
    &mut self,
    app_command: AppCommand,
    response_tx: &mpsc::UnboundedSender<Message>,
    wm: &mut WindowManager,
    config: &mut UserConfig,
  ) -> anyhow::Result<ClientResponseData> {
    let response_data = match app_command {
      AppCommand::Query { command } => match command {
        QueryCommand::Windows => {
          ClientResponseData::Windows(WindowsData {
            windows: wm
              .state
              .windows()
              .into_iter()
              .map(|window| window.to_dto())
              .try_collect()?,
          })
        }
        QueryCommand::Workspaces => {
          ClientResponseData::Workspaces(WorkspacesData {
            workspaces: wm
              .state
              .workspaces()
              .into_iter()
              .map(|workspace| workspace.to_dto())
              .try_collect()?,
          })
        }
        QueryCommand::Monitors => {
          ClientResponseData::Monitors(MonitorsData {
            monitors: wm
              .state
              .monitors()
              .into_iter()
              .map(|monitor| monitor.to_dto())
              .try_collect()?,
          })
        }
        QueryCommand::BindingModes => {
          ClientResponseData::BindingModes(BindingModesData {
            binding_modes: wm.state.binding_modes.clone(),
          })
        }
        QueryCommand::Focused => {
          let focused_container = wm
            .state
            .focused_container()
            .context("No focused container.")?;

          ClientResponseData::Focused(FocusedData {
            focused: focused_container.to_dto()?,
          })
        }
        QueryCommand::AppMetadata => {
          ClientResponseData::AppMetadata(AppMetadataData {
            version: env!("VERSION_NUMBER").to_string(),
          })
        }
        QueryCommand::TilingDirection => {
          let direction_container = wm
            .state
            .focused_container()
            .and_then(|focused| focused.direction_container())
            .context("No direction container.")?;

          ClientResponseData::TilingDirection(TilingDirectionData {
            direction_container: direction_container.to_dto()?,
            tiling_direction: direction_container.tiling_direction(),
          })
        }
        QueryCommand::Paused => {
          ClientResponseData::Paused(wm.state.is_paused)
        }
      },
      AppCommand::Command {
        subject_container_id,
        command,
      } => {
        let subject_container_id = wm.process_commands(
          &vec![command],
          subject_container_id,
          config,
        )?;

        ClientResponseData::Command(CommandData {
          subject_container_id,
        })
      }
      AppCommand::Sub { events } => {
        info!("New event subscription: {:?}", events);
        let subscription_id =
          self.subscriptions.add(events, response_tx.clone());

        ClientResponseData::EventSubscribe(EventSubscribeData {
          subscription_id,
        })
      }
      AppCommand::Unsub { subscription_id } => {
        self.subscriptions.remove(subscription_id);
        ClientResponseData::EventUnsubscribe
      }
      AppCommand::Start { .. } => bail!("Unsupported IPC command."),
    };

    Ok(response_data)
  }

  fn to_client_response_msg(
    client_message: String,
    response_data: anyhow::Result<ClientResponseData>,
  ) -> anyhow::Result<Message> {
    let error = response_data.as_ref().err().map(ToString::to_string);
    let success = response_data.as_ref().is_ok();

    let message = ServerMessage::ClientResponse(ClientResponseMessage {
      client_message,
      data: response_data.ok(),
      error,
      success,
    });

    let message_json = serde_json::to_string(&message)?;
    Ok(Message::Text(message_json.into()))
  }

  fn to_event_subscription_msg(
    subscription_id: Uuid,
    event: WmEvent,
  ) -> anyhow::Result<Message> {
    let message =
      ServerMessage::EventSubscription(EventSubscriptionMessage {
        data: Some(event),
        error: None,
        subscription_id,
        success: true,
      });

    let message_json = serde_json::to_string(&message)?;
    Ok(Message::Text(message_json.into()))
  }

  pub fn process_event(&mut self, event: &WmEvent) -> anyhow::Result<()> {
    let event_type = match event {
      WmEvent::ApplicationExiting => SubscribableEvent::ApplicationExiting,
      WmEvent::BindingModesChanged { .. } => {
        SubscribableEvent::BindingModesChanged
      }
      WmEvent::FocusChanged { .. } => SubscribableEvent::FocusChanged,
      WmEvent::FocusedContainerMoved { .. } => {
        SubscribableEvent::FocusedContainerMoved
      }
      WmEvent::MonitorAdded { .. } => SubscribableEvent::MonitorAdded,
      WmEvent::MonitorUpdated { .. } => SubscribableEvent::MonitorUpdated,
      WmEvent::MonitorRemoved { .. } => SubscribableEvent::MonitorRemoved,
      WmEvent::TilingDirectionChanged { .. } => {
        SubscribableEvent::TilingDirectionChanged
      }
      WmEvent::LayoutChanged { .. } => SubscribableEvent::LayoutChanged,
      WmEvent::UserConfigChanged { .. } => {
        SubscribableEvent::UserConfigChanged
      }
      WmEvent::WindowManaged { .. } => SubscribableEvent::WindowManaged,
      WmEvent::WindowUnmanaged { .. } => {
        SubscribableEvent::WindowUnmanaged
      }
      WmEvent::WindowUrgencyChanged { .. } => {
        SubscribableEvent::WindowUrgencyChanged
      }
      WmEvent::WorkspaceActivated { .. } => {
        SubscribableEvent::WorkspaceActivated
      }
      WmEvent::WorkspaceDeactivated { .. } => {
        SubscribableEvent::WorkspaceDeactivated
      }
      WmEvent::WorkspaceUpdated { .. } => {
        SubscribableEvent::WorkspaceUpdated
      }
      WmEvent::PauseChanged { .. } => SubscribableEvent::PauseChanged,
    };

    self.subscriptions.send(&event_type, event)
  }

  pub fn stop(&self) {
    info!("Shutting down IPC server.");
    self.abort_handle.abort();
  }
}

impl Drop for IpcServer {
  fn drop(&mut self) {
    self.stop();
  }
}

#[cfg(test)]
mod tests {
  use tokio::sync::mpsc;
  use wm_common::{SubscribableEvent, WmEvent};

  use super::Subscriptions;

  fn pause(subscriptions: &mut Subscriptions) {
    subscriptions
      .send(
        &SubscribableEvent::PauseChanged,
        &WmEvent::PauseChanged { is_paused: true },
      )
      .expect("event is sent");
  }

  #[test]
  fn a_burst_of_events_reaches_a_client_that_reads_them_later() {
    let mut subscriptions = Subscriptions::default();
    let (tx, mut rx) = mpsc::unbounded_channel();
    subscriptions.add(vec![SubscribableEvent::PauseChanged], tx);

    for _ in 0..100 {
      pause(&mut subscriptions);
    }

    let received = std::iter::from_fn(|| rx.try_recv().ok()).count();
    assert_eq!(received, 100);
  }

  #[test]
  fn events_go_to_subscribed_clients_until_they_leave() {
    let mut subscriptions = Subscriptions::default();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (other_tx, mut other_rx) = mpsc::unbounded_channel();
    let id = subscriptions.add(vec![SubscribableEvent::All], tx);
    subscriptions.add(vec![SubscribableEvent::FocusChanged], other_tx);

    pause(&mut subscriptions);
    assert!(rx.try_recv().is_ok());
    assert!(other_rx.try_recv().is_err());

    subscriptions.remove(id);
    drop(other_rx);
    pause(&mut subscriptions);
    assert!(rx.try_recv().is_err());
    assert!(subscriptions.0.is_empty());
  }
}
