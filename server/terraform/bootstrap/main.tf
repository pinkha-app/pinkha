# Run once, before anything else: the bucket and lock table that hold the state
# of ../. Their own state stays local (gitignored) — it describes two resources
# that are never meant to change.

terraform {
  required_version = ">= 1.5"
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.0"
    }
  }
}

variable "profile" {
  type    = string
  default = "default"
}

provider "aws" {
  region  = "eu-west-3"
  profile = var.profile

  default_tags {
    tags = {
      Project = "pinkha"
      Managed = "terraform"
    }
  }
}

data "aws_caller_identity" "current" {}

resource "aws_s3_bucket" "state" {
  bucket = "pinkha-terraform-state-${data.aws_caller_identity.current.account_id}"

  lifecycle {
    prevent_destroy = true
  }
}

# A bad apply can be undone by restoring the previous state version.
resource "aws_s3_bucket_versioning" "state" {
  bucket = aws_s3_bucket.state.id
  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_s3_bucket_public_access_block" "state" {
  bucket                  = aws_s3_bucket.state.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

# Terraform 1.5 locks through DynamoDB; 1.10+ could lock in S3 alone.
resource "aws_dynamodb_table" "locks" {
  name         = "pinkha-terraform-locks"
  billing_mode = "PAY_PER_REQUEST"
  hash_key     = "LockID"

  attribute {
    name = "LockID"
    type = "S"
  }
}

output "backend_hcl" {
  description = "Paste into ../backend.hcl (gitignored)."
  value       = <<-HCL
    bucket         = "${aws_s3_bucket.state.id}"
    key            = "pinkha/server.tfstate"
    region         = "eu-west-3"
    dynamodb_table = "${aws_dynamodb_table.locks.name}"
    encrypt        = true
    profile        = "${var.profile}"
  HCL
}
