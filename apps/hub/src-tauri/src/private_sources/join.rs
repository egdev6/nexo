//! Running a few futures together without a task per future.
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;

pub(crate) type Job<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Drive every future to completion together and return the outputs in the order given.
///
/// There is no spawning, so the futures may borrow from the caller. Used for the handful of
/// sources and images that are fetched at once.
pub(crate) async fn join_all<T>(mut jobs: Vec<Job<'_, T>>) -> Vec<T> {
    let mut done: Vec<Option<T>> = jobs.iter().map(|_| None).collect();
    poll_fn(|cx| {
        let mut pending = false;
        for (job, slot) in jobs.iter_mut().zip(done.iter_mut()) {
            if slot.is_none() {
                match job.as_mut().poll(cx) {
                    Poll::Ready(value) => *slot = Some(value),
                    Poll::Pending => pending = true,
                }
            }
        }
        if pending {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await;
    done.into_iter()
        .map(|slot| slot.expect("every job finished"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn outputs_come_back_in_the_order_given_whatever_finishes_first() {
        let order = Mutex::new(Vec::new());
        let jobs: Vec<Job<'_, usize>> = (0..4_usize)
            .map(|index| {
                let order = &order;
                Box::pin(async move {
                    for _ in 0..(4 - index) {
                        tokio::task::yield_now().await;
                    }
                    order.lock().unwrap().push(index);
                    index * 10
                }) as Job<'_, usize>
            })
            .collect();
        assert_eq!(join_all(jobs).await, [0, 10, 20, 30]);
        // The last given finished first: they really ran together.
        assert_eq!(*order.lock().unwrap(), [3, 2, 1, 0]);
    }

    #[tokio::test]
    async fn futures_borrow_from_the_caller_and_an_empty_list_finishes() {
        let text = String::from("borrowed");
        let jobs: Vec<Job<'_, usize>> = vec![Box::pin(async { text.len() })];
        assert_eq!(join_all(jobs).await, [8]);
        assert!(join_all::<()>(vec![]).await.is_empty());
    }

    #[tokio::test]
    async fn each_future_is_polled_to_completion_exactly_once() {
        let finished = AtomicUsize::new(0);
        let jobs: Vec<Job<'_, ()>> = (0..5)
            .map(|_| {
                let finished = &finished;
                Box::pin(async move {
                    tokio::task::yield_now().await;
                    finished.fetch_add(1, Ordering::SeqCst);
                }) as Job<'_, ()>
            })
            .collect();
        join_all(jobs).await;
        assert_eq!(finished.load(Ordering::SeqCst), 5);
    }
}
