/// Fixed-capacity circular buffer for mono 16-bit PCM audio samples.
///
/// Tracks a monotonic sample clock (`total_samples_written`) so notes and
/// triggers captured while buffering can be mapped back to exact time offsets
/// when a buffer snapshot is materialized into a WAV file.
#[derive(Debug, Clone)]
pub struct AudioRingBuffer {
    buf: Vec<i16>,
    capacity: usize,
    write_pos: usize,
    len: usize,
    total_samples_written: u64,
}

impl AudioRingBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            buf: vec![0; capacity],
            capacity,
            write_pos: 0,
            len: 0,
            total_samples_written: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn total_samples_written(&self) -> u64 {
        self.total_samples_written
    }

    /// Global sample index of the oldest sample currently retained in the buffer.
    pub fn start_sample_index(&self) -> u64 {
        self.total_samples_written.saturating_sub(self.len as u64)
    }

    /// Appends samples to the circular buffer without heap reallocation.
    pub fn push_slice(&mut self, samples: &[i16]) {
        if samples.is_empty() {
            return;
        }

        self.total_samples_written = self
            .total_samples_written
            .saturating_add(samples.len() as u64);

        if self.capacity == 0 {
            return;
        }

        if samples.len() >= self.capacity {
            let tail = &samples[samples.len() - self.capacity..];
            self.buf[..self.capacity].copy_from_slice(tail);
            self.write_pos = 0;
            self.len = self.capacity;
            return;
        }

        let first = (self.capacity - self.write_pos).min(samples.len());
        self.buf[self.write_pos..self.write_pos + first].copy_from_slice(&samples[..first]);

        let remaining = samples.len() - first;
        if remaining > 0 {
            self.buf[..remaining].copy_from_slice(&samples[first..]);
        }

        self.write_pos = (self.write_pos + samples.len()) % self.capacity;
        self.len = (self.len + samples.len()).min(self.capacity);
    }

    /// Returns all currently buffered samples in chronological order alongside the
    /// monotonic global index of the first sample in the returned vector.
    pub fn snapshot(&self) -> (Vec<i16>, u64) {
        let start_idx = self.start_sample_index();
        if self.len == 0 || self.capacity == 0 {
            return (Vec::new(), start_idx);
        }

        let mut out = Vec::with_capacity(self.len);
        if self.len < self.capacity {
            // Buffer has not wrapped yet: oldest sample is at index 0.
            let start = self.write_pos.saturating_sub(self.len);
            if start + self.len <= self.capacity && start == 0 {
                out.extend_from_slice(&self.buf[..self.len]);
            } else {
                // Defensive fallback in case resize left write_pos != len
                let read_start = (self.write_pos + self.capacity - self.len) % self.capacity;
                let first = (self.capacity - read_start).min(self.len);
                out.extend_from_slice(&self.buf[read_start..read_start + first]);
                let rest = self.len - first;
                if rest > 0 {
                    out.extend_from_slice(&self.buf[..rest]);
                }
            }
        } else {
            // Buffer is full: oldest sample is at write_pos.
            out.extend_from_slice(&self.buf[self.write_pos..]);
            out.extend_from_slice(&self.buf[..self.write_pos]);
        }

        (out, start_idx)
    }

    /// Resizes the buffer capacity while preserving the most recent samples and
    /// keeping `total_samples_written` monotonic.
    pub fn resize(&mut self, new_capacity: usize) {
        if new_capacity == self.capacity {
            return;
        }

        let (recent, _) = self.snapshot();
        let keep = recent.len().min(new_capacity);
        let mut new_buf = vec![0; new_capacity];
        if keep > 0 {
            let src_start = recent.len() - keep;
            new_buf[..keep].copy_from_slice(&recent[src_start..]);
        }

        self.buf = new_buf;
        self.capacity = new_capacity;
        self.len = keep;
        self.write_pos = if new_capacity == 0 {
            0
        } else {
            keep % new_capacity
        };
    }

    /// Clears retained samples (e.g. on sample-rate change) while keeping the
    /// sample counter monotonic.
    pub fn clear(&mut self) {
        self.len = 0;
        self.write_pos = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::AudioRingBuffer;

    #[test]
    fn wrap_around_preserves_exact_chronological_order() {
        let mut rb = AudioRingBuffer::new(5);
        rb.push_slice(&[1, 2, 3]);
        assert_eq!(rb.snapshot(), (vec![1, 2, 3], 0));

        rb.push_slice(&[4, 5, 6, 7]);
        let (snap, start) = rb.snapshot();
        assert_eq!(snap, vec![3, 4, 5, 6, 7]);
        assert_eq!(start, 2);
        assert_eq!(rb.total_samples_written(), 7);
    }

    #[test]
    fn push_larger_than_capacity_keeps_latest_samples() {
        let mut rb = AudioRingBuffer::new(4);
        rb.push_slice(&[10, 20, 30, 40, 50, 60]);
        assert_eq!(rb.snapshot(), (vec![30, 40, 50, 60], 2));
        assert_eq!(rb.total_samples_written(), 6);
    }

    #[test]
    fn resize_shrink_and_grow_keeps_recent_samples_and_clock() {
        let mut rb = AudioRingBuffer::new(6);
        rb.push_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(rb.snapshot(), (vec![3, 4, 5, 6, 7, 8], 2));

        rb.resize(3);
        assert_eq!(rb.capacity(), 3);
        assert_eq!(rb.snapshot(), (vec![6, 7, 8], 5));
        assert_eq!(rb.total_samples_written(), 8);

        rb.resize(5);
        assert_eq!(rb.capacity(), 5);
        assert_eq!(rb.snapshot(), (vec![6, 7, 8], 5));

        rb.push_slice(&[9, 10, 11]);
        assert_eq!(rb.snapshot(), (vec![7, 8, 9, 10, 11], 6));
        assert_eq!(rb.total_samples_written(), 11);
    }
}
