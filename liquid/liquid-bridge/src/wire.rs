use meta_harness_core::DeviceCall;
use meta_harness_core::remote::{DeviceReader, DeviceWriter, Host, Stream};

pub(crate) type Heard<T> = Result<Option<T>, String>;

pub(crate) trait Wire: Clone + Send + Sync + 'static {
    type Calls: Send;
    type Reader: Send;
    type Writer: Send;

    fn calls(&self) -> impl Future<Output = Result<Self::Calls, String>> + Send;
    fn next(calls: &mut Self::Calls) -> impl Future<Output = Heard<DeviceCall>> + Send;
    fn take(
        &self,
        connection: &str,
    ) -> impl Future<Output = Result<(Self::Reader, Self::Writer), String>> + Send;
    fn read(from: &mut Self::Reader) -> impl Future<Output = Heard<Vec<u8>>> + Send;
    fn write(
        to: &mut Self::Writer,
        bytes: &[u8],
    ) -> impl Future<Output = Result<(), String>> + Send;
}

impl Wire for Host {
    type Calls = Stream<DeviceCall>;
    type Reader = DeviceReader;
    type Writer = DeviceWriter;

    async fn calls(&self) -> Result<Self::Calls, String> {
        self.device_calls().await
    }

    async fn next(calls: &mut Self::Calls) -> Heard<DeviceCall> {
        calls.recv().await
    }

    async fn take(&self, connection: &str) -> Result<(DeviceReader, DeviceWriter), String> {
        Ok(self.take_device_call(connection).await?.split())
    }

    async fn read(from: &mut DeviceReader) -> Heard<Vec<u8>> {
        from.read().await
    }

    async fn write(to: &mut DeviceWriter, bytes: &[u8]) -> Result<(), String> {
        to.write(bytes).await
    }
}
