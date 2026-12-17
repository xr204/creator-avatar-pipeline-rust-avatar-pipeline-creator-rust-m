use avatar_pipeline::InfraiClient;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

fn block_on<F: Future>(mut future: F) -> F::Output {
    fn noop(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut context = Context::from_waker(&waker);
    let mut future = unsafe { Pin::new_unchecked(&mut future) };
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!(
            "usage: avatar-worker USER_ID FILENAME IMAGE_DATA_FILE (base64, data URI, or URL)"
        );
        std::process::exit(2);
    }
    let image = std::fs::read_to_string(&args[3]).expect("read image data file");
    let client = InfraiClient::from_env().expect("set INFRAI_API_KEY");
    let avatar = block_on(client.process_avatar(&args[1], &args[2], image.trim()))
        .expect("avatar processing request");
    println!("avatar record updated: {avatar}");
}
