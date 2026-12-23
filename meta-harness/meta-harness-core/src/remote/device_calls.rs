use base64::Engine as _;

use super::{Host, Stream};
use crate::api::{self, Call, DEVICE_WRITE, DeviceCall, DeviceCallRefusal};

pub struct DeviceLine {
    reader: DeviceReader,
    writer: DeviceWriter,
}

pub struct DeviceReader(Stream<String>);

pub struct DeviceWriter {
    host: Host,
    connection: String,
}

impl DeviceLine {
    fn new(host: &Host, connection: String, bytes: Stream<String>) -> Self {
        Self {
            reader: DeviceReader(bytes),
            writer: DeviceWriter {
                host: host.clone(),
                connection,
            },
        }
    }

    pub async fn read(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.reader.read().await
    }

    pub async fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.writer.write(bytes).await
    }

    pub fn split(self) -> (DeviceReader, DeviceWriter) {
        (self.reader, self.writer)
    }
}

impl DeviceReader {
    pub async fn read(&mut self) -> Result<Option<Vec<u8>>, String> {
        let Some(text) = self.0.recv().await? else {
            return Ok(None);
        };
        base64::engine::general_purpose::STANDARD
            .decode(text)
            .map(Some)
            .map_err(|e| format!("Meta-Harness answered unexpectedly: {e}"))
    }
}

impl DeviceWriter {
    pub async fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        for part in bytes.chunks(DEVICE_WRITE) {
            let call = Call::WriteToDeviceLine {
                connection: self.connection.clone(),
                data: base64::engine::general_purpose::STANDARD.encode(part),
            };
            self.host.call::<()>(call).await?;
        }
        Ok(())
    }
}

impl Host {
    pub async fn device_calls(&self) -> Result<Stream<DeviceCall>, String> {
        self.items(api::Stream::DeviceCalls).await
    }

    pub async fn take_device_call(&self, connection: &str) -> Result<DeviceLine, String> {
        let taken = api::Stream::TakeDeviceCall(connection.to_owned());
        let bytes = self.items(taken).await?;
        Ok(DeviceLine::new(self, connection.to_owned(), bytes))
    }

    pub async fn call_device(
        &self,
        thread: &str,
    ) -> Result<Result<DeviceLine, DeviceCallRefusal>, String> {
        let called = api::Stream::CallDevice(thread.to_owned());
        let (answer, bytes): (Result<String, DeviceCallRefusal>, _) = self.stream(called).await?;
        Ok(answer.map(|connection| DeviceLine::new(self, connection, bytes)))
    }
}
