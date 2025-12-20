//! Sandboxed file operations tool.
//!
//! Provides read, write, append, list, and delete operations within
//! a restricted base directory to prevent unauthorized file access.

use super::Tool;
use super::result::ToolOutput;
use super::schema::{FileOperationInput, schema_to_json};
use crate::error::{FileError, ToolError};
use async_trait::async_trait;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tokio::fs;

pub struct FileTool {
    base_dir: PathBuf,
}

impl FileTool {
    pub fn new(base_dir: PathBuf) -> Self {
        Self { base_dir }
    }

    fn validate_path(&self, user_path: &str) -> Result<PathBuf, FileError> {
        // Handle empty path, ".", or "./" as the base directory itself
        let user_path = user_path.trim();
        if user_path.is_empty() || user_path == "." || user_path == "./" {
            // Return the base directory itself for listing
            return self
                .base_dir
                .canonicalize()
                .map_err(|e| FileError::PathValidation(format!("Invalid base directory: {}", e)));
        }

        // Strip leading "./" if present
        let user_path = user_path.strip_prefix("./").unwrap_or(user_path);

        if Path::new(user_path).is_absolute() {
            return Err(FileError::PathValidation(
                "Absolute paths are not allowed".to_string(),
            ));
        }

        // Check for path traversal attempts
        let path = Path::new(user_path);
        for component in path.components() {
            match component {
                std::path::Component::ParentDir => {
                    return Err(FileError::PathValidation(
                        "Path traversal (..) is not allowed".to_string(),
                    ));
                }
                // Allow CurDir (.) in the middle of paths like "./foo"
                // since we've already stripped leading "./"
                std::path::Component::CurDir => {
                    return Err(FileError::PathValidation(
                        "Path traversal (.) is not allowed in the middle of paths".to_string(),
                    ));
                }
                _ => {}
            }
        }

        let full_path = self.base_dir.join(user_path);

        let parent = full_path
            .parent()
            .ok_or_else(|| FileError::PathValidation("No parent directory".to_string()))?;

        let canonical_base = self
            .base_dir
            .canonicalize()
            .map_err(|e| FileError::PathValidation(format!("Invalid base directory: {}", e)))?;

        let canonical_path = if parent.exists() {
            let canonical_parent = parent
                .canonicalize()
                .map_err(|e| FileError::PathValidation(format!("Invalid parent path: {}", e)))?;

            if !canonical_parent.starts_with(&canonical_base) {
                return Err(FileError::SandboxEscape {
                    path: user_path.to_string(),
                });
            }

            let file_name = full_path.file_name().ok_or_else(|| {
                FileError::PathValidation("Invalid path: no file name".to_string())
            })?;
            canonical_parent.join(file_name)
        } else {
            let normalized = full_path.components().collect::<PathBuf>();

            if !normalized.starts_with(&self.base_dir) {
                return Err(FileError::SandboxEscape {
                    path: user_path.to_string(),
                });
            }

            normalized
        };

        if canonical_path
            .extension()
            .is_some_and(|ext| ext == "exe" || ext == "sh" || ext == "bat")
        {
            return Err(FileError::ExecutableNotAllowed(
                canonical_path.display().to_string(),
            ));
        }

        Ok(canonical_path)
    }

    async fn read_file(&self, path: &Path) -> Result<String, FileError> {
        fs::read_to_string(path).await.map_err(FileError::Io)
    }

    async fn write_file(&self, path: &Path, content: &str) -> Result<String, FileError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).await.map_err(FileError::Io)?;
        }

        fs::write(path, content).await.map_err(FileError::Io)?;

        Ok("File written successfully (overwrote existing content)".to_string())
    }

    async fn append_file(&self, path: &Path, content: &str) -> Result<String, FileError> {
        use tokio::fs::OpenOptions;
        use tokio::io::AsyncWriteExt;

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).await.map_err(FileError::Io)?;
        }

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await
            .map_err(FileError::Io)?;

        file.write_all(content.as_bytes())
            .await
            .map_err(FileError::Io)?;

        Ok("Content appended to file successfully".to_string())
    }

    async fn list_directory(&self, path: &Path) -> Result<String, FileError> {
        let mut entries = Vec::new();
        let mut dir = fs::read_dir(path).await.map_err(FileError::Io)?;

        while let Some(entry) = dir.next_entry().await.map_err(FileError::Io)? {
            let name = entry.file_name().to_string_lossy().to_string();
            let file_type = entry.file_type().await.map_err(FileError::Io)?;

            let kind = if file_type.is_dir() { "dir" } else { "file" };
            entries.push(format!("{}: {}", kind, name));
        }

        Ok(entries.join("\n"))
    }
}

#[async_trait]
impl Tool for FileTool {
    fn name(&self) -> &str {
        "file_operations"
    }

    fn description(&self) -> &str {
        "File operations. Operations: 'read' (read file), 'write' (OVERWRITES entire file), 'append' (adds to end of file), 'list' (list directory). Input: {\"operation\": \"read|write|append|list\", \"path\": \"file.txt\", \"content\": \"...\" (for write/append)}"
    }

    fn schema(&self) -> Value {
        schema_to_json::<FileOperationInput>()
    }

    async fn execute(&self, params: Value) -> anyhow::Result<ToolOutput> {
        let start = Instant::now();

        let operation = params["operation"]
            .as_str()
            .ok_or_else(|| ToolError::MissingParameter("operation".to_string()))?;

        let path_str = params["path"]
            .as_str()
            .ok_or_else(|| ToolError::MissingParameter("path".to_string()))?;

        let validated_path = self
            .validate_path(path_str)
            .map_err(ToolError::FileOperation)?;

        let (result_content, op_name) = match operation {
            "read" => {
                let content = self
                    .read_file(&validated_path)
                    .await
                    .map_err(ToolError::FileOperation)?;
                (Some(content), "read")
            }
            "write" => {
                let content = params["content"]
                    .as_str()
                    .ok_or_else(|| ToolError::MissingParameter("content".to_string()))?;

                let msg = self
                    .write_file(&validated_path, content)
                    .await
                    .map_err(ToolError::FileOperation)?;
                (Some(msg), "write")
            }
            "append" => {
                let content = params["content"]
                    .as_str()
                    .ok_or_else(|| ToolError::MissingParameter("content".to_string()))?;

                let msg = self
                    .append_file(&validated_path, content)
                    .await
                    .map_err(ToolError::FileOperation)?;
                (Some(msg), "append")
            }
            "list" => {
                let listing = self
                    .list_directory(&validated_path)
                    .await
                    .map_err(ToolError::FileOperation)?;
                (Some(listing), "list")
            }
            _ => {
                return Err(ToolError::InvalidParameter {
                    param: "operation".to_string(),
                    reason: format!(
                        "Unknown operation '{}'. Valid: read, write, append, list",
                        operation
                    ),
                }
                .into());
            }
        };

        Ok(ToolOutput::file(
            self.name(),
            path_str.to_string(),
            op_name.to_string(),
            result_content,
            start.elapsed(),
        ))
    }
}
