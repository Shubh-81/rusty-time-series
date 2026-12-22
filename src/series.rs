use crate::chunk::{AppendError, Chunk};

/// An append-only, compressed time series.
///
/// Samples must be appended in strictly increasing timestamp order. Data is
/// stored in chunks of up to 120 samples; full chunks are sealed and never
/// written again.
pub struct Series {
    sealed: Vec<Chunk>,
    head: Chunk,
}

impl Default for Series {
    fn default() -> Self {
        Self::new()
    }
}

impl Series {
    /// Creates an empty series.
    pub fn new() -> Self {
        Self {
            sealed: vec![],
            head: Chunk::new(None),
        }
    }

    /// Appends a sample.
    ///
    /// Returns [`AppendError::OutOfOrder`] if `t` is not strictly greater than
    /// the last appended timestamp. A rejected sample leaves the series unchanged.
    pub fn append(&mut self, t: i64, v: f64) -> Result<(), AppendError> {
        if self.head.is_full() {
            let prev_t = self.head.max_t;
            let full = std::mem::replace(&mut self.head, Chunk::new(Some(prev_t)));
            self.sealed.push(full);
        }
        self.head.append(t, v)
    }

    /// Returns all samples with `start <= t <= end` (both bounds inclusive),
    /// in timestamp order. Chunks that cannot overlap the range are skipped
    /// without being decoded.
    pub fn query(&self, start: i64, end: i64) -> Vec<(i64, f64)> {
        let mut res = vec![];
        for chunk in self.sealed.iter().chain(std::iter::once(&self.head)) {
            if chunk.max_t < start || chunk.min_t > end {
                continue;
            }

            for itr in chunk.iter() {
                if itr.0 >= start && itr.0 <= end {
                    res.push(itr);
                }
            }
        }

        res
    }

    /// Total encoded size of all chunks in bytes.
    pub fn size_bytes(&self) -> usize {
        self.sealed.iter().map(|c| c.size_bytes()).sum::<usize>() + self.head.size_bytes()
    }
}

#[cfg(test)]
mod tests {
    use crate::series::Series;

    #[test]
    fn test_series_append_query() {
        let mut series = Series::new();

        assert_eq!(series.append(10, 1.5), Ok(()));
        assert_eq!(series.sealed.len(), 0);
        assert_eq!(series.head.is_full(), false);
        assert_eq!(series.head.max_t, 10);
        assert_eq!(series.head.min_t, 10);

        assert_eq!(series.append(20, 1.5), Ok(()));
        assert_eq!(series.sealed.len(), 0);
        assert_eq!(series.head.is_full(), false);
        assert_eq!(series.head.max_t, 20);
        assert_eq!(series.head.min_t, 10);

        assert_eq!(series.append(25, 3.5), Ok(()));
        assert_eq!(series.sealed.len(), 0);
        assert_eq!(series.head.is_full(), false);
        assert_eq!(series.head.max_t, 25);
        assert_eq!(series.head.min_t, 10);

        let qr = series.query(5, 15);
        assert_eq!(qr, vec![(10, 1.5)]);
        let qr = series.query(5, 15);
        assert_eq!(qr, vec![(10, 1.5)]);

        let qr = series.query(5, 20);
        assert_eq!(qr, vec![(10, 1.5), (20, 1.5)]);

        let qr = series.query(5, 30);
        assert_eq!(qr, vec![(10, 1.5), (20, 1.5), (25, 3.5)]);
    }
}
