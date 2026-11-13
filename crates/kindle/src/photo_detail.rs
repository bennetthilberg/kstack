use crate::live::picture_path;
use kstack_core::{app::App, gfx::Bitmap, model::Connection, ui::reader::Overlay};
use kstack_kindle::{
    api::Client,
    picture::{self, Size},
};
use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

struct Request {
    src: String,
    size: Size,
    online: bool,
}

pub struct PhotoDetail {
    requests: Sender<Request>,
    results: Receiver<(String, Option<Bitmap>)>,
    in_flight: Option<String>,
    attempted: Option<(String, bool)>,
    cached: Option<(String, Arc<Bitmap>)>,
}

impl PhotoDetail {
    pub fn start() -> Self {
        let (requests, incoming) = mpsc::channel::<Request>();
        let (finished, results) = mpsc::channel();
        thread::spawn(move || {
            let mut client = Client::for_detail();
            while let Ok(request) = incoming.recv() {
                let image = picture::fetch(
                    &mut client,
                    &request.src,
                    &picture_path(&request.src, "detail"),
                    request.size,
                    request.online,
                );
                if finished.send((request.src, image)).is_err() {
                    break;
                }
            }
        });
        Self {
            requests,
            results,
            in_flight: None,
            attempted: None,
            cached: None,
        }
    }

    pub fn update(&mut self, app: &mut App) -> bool {
        if let Ok((src, image)) = self.results.try_recv() {
            self.in_flight = None;
            if let Some(image) = image {
                self.cached = Some((src, Arc::new(image)));
            }
        }
        let Some(reader) = &mut app.reader else {
            self.attempted = None;
            return false;
        };
        let Overlay::Photo(photo) = &mut reader.overlay else {
            self.attempted = None;
            return false;
        };
        let src = &photo.image.src;
        let Some(preview) = app
            .images
            .get(src)
            .filter(|preview| photo.needs_detail(&app.frame, preview))
        else {
            return false;
        };
        if let Some((cached_src, bitmap)) = &self.cached
            && cached_src == src
        {
            photo.set_detail(bitmap.clone());
            return true;
        }
        if self.in_flight.is_some() || !src.starts_with("https://") {
            return false;
        }
        let online = app.library.connection != Connection::WifiOff;
        if self
            .attempted
            .as_ref()
            .is_some_and(|(previous, was_online)| previous == src && *was_online == online)
        {
            return false;
        }
        let request = Request {
            src: src.clone(),
            size: Size::Detail {
                width: preview.width,
                height: preview.height,
            },
            online,
        };
        self.attempted = Some((src.clone(), online));
        if self.requests.send(request).is_ok() {
            self.in_flight = Some(src.clone());
        }
        false
    }
}
