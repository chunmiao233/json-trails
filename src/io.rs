use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::error::{Error, IoOperation, Source};

const BUFFER_CAPACITY: usize = 64 * 1024;
type Result<T> = std::result::Result<T, Error>;

struct Retry<R>(R);

impl<R: Read> Read for Retry<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.0.read(buffer) {
                Err(cause)
                    if cause.kind() == io::ErrorKind::Interrupted =>
                {
                    continue;
                }
                result => return result,
            }
        }
    }
}

fn read_error(source: &Source, cause: io::Error) -> Error {
    Error::from_io(source.clone(), IoOperation::Read, cause)
}

type Reader = BufReader<Retry<Box<dyn Read>>>;
pub struct Input(Source, Reader);

impl Input {
    pub fn stdin() -> Self {
        let source = Source::Stdin;
        let reader: Box<dyn Read> = Box::new(io::stdin());
        let reader = BufReader::with_capacity(
            BUFFER_CAPACITY,
            Retry(reader),
        );
        Self(source, reader)
    }

    pub fn open_file(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let source = Source::File(path.to_path_buf());
        let file = loop {
            match File::open(path) {
                Ok(file) => break file,
                Err(cause)
                    if cause.kind() == io::ErrorKind::Interrupted =>
                {
                    continue;
                }
                Err(cause) => {
                    return Err(Error::from_io(
                        source.clone(),
                        IoOperation::Open,
                        cause,
                    ));
                }
            }
        };
        let reader: Box<dyn Read> = Box::new(file);
        let reader = BufReader::with_capacity(
            BUFFER_CAPACITY,
            Retry(reader),
        );
        Ok(Self(source, reader))
    }

    pub fn source(&self) -> &Source {
        &self.0
    }

    pub fn fill_buf(&mut self) -> Result<&[u8]> {
        let source = &self.0;
        self.1
            .fill_buf()
            .map_err(|cause| read_error(source, cause))
    }

    pub fn consume(&mut self, amount: usize) {
        self.1.consume(amount);
    }

    pub fn read_until(
        &mut self,
        delimiter: u8,
        out: &mut Vec<u8>,
    ) -> Result<usize> {
        let source = &self.0;
        self.1
            .read_until(delimiter, out)
            .map_err(|cause| read_error(source, cause))
    }

    pub fn read_all(&mut self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let source = &self.0;
        self.1
            .read_to_end(&mut bytes)
            .map_err(|cause| read_error(source, cause))?;
        Ok(bytes)
    }
}

fn write_error(cause: io::Error) -> Error {
    Error::from_io(Source::Stdout, IoOperation::Write, cause)
}
pub struct Output(BufWriter<io::Stdout>);

impl Output {
    pub fn stdout() -> Self {
        Self(BufWriter::with_capacity(BUFFER_CAPACITY, io::stdout()))
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> Result<()> {
        self.0.write_all(bytes).map_err(write_error)
    }

    pub fn write_str(&mut self, text: &str) -> Result<()> {
        self.write_all(text.as_bytes())
    }

    pub fn flush(&mut self) -> Result<()> {
        self.0.flush().map_err(write_error)
    }
}

pub struct OutputAdapter<'a>(&'a mut Output, Option<Error>);

impl<'a> OutputAdapter<'a> {
    pub fn new(output: &'a mut Output) -> Self {
        let failure = None;
        Self(output, failure)
    }

    pub fn finish(mut self, result: io::Result<()>) -> Result<()> {
        if let Some(error) = self.1.take() {
            return Err(error);
        }
        result.map_err(write_error)?;
        self.0.flush()
    }

    fn fail(&mut self, error: Error) -> io::Error {
        self.1 = Some(error);
        io::Error::other("output failed")
    }
}

impl Write for OutputAdapter<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if self.1.is_some() {
            return Err(io::Error::other("output failed"));
        }
        match self.0.write_all(buffer) {
            Ok(()) => Ok(buffer.len()),
            Err(error) => Err(self.fail(error)),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.1.is_some() {
            return Err(io::Error::other("output failed"));
        }
        self.0.flush().map_err(|error| self.fail(error))
    }
}
