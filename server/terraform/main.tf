# Pinkha's server side: published pages (phase 5 of utilities/docs/PINKHA-CLOUD.md).
#
# Nothing here is applied yet. Read README.md before the first `terraform apply`:
# the state bucket must exist first, and the deploy identity needs the rights
# listed in iam/pinkha-deploy.json.

terraform {
  # 1.5.7 is the version Homebrew ships. S3-native state locking needs 1.10,
  # hence the DynamoDB lock table created by bootstrap/.
  required_version = ">= 1.5"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.0"
    }
  }

  # Partial configuration: the bucket name carries the AWS account id, and this
  # repository is public. Values live in the gitignored backend.hcl.
  backend "s3" {}
}

# The AWS account is shared with La Bible ONT (decision of 2026-12-16). Every
# resource carries Project = "pinkha" so the budget in budget.tf can count
# Pinkha alone; ONT tags its own resources with the same key.
provider "aws" {
  region  = var.region
  profile = var.profile

  default_tags {
    tags = {
      Project = "pinkha"
      Managed = "terraform"
    }
  }
}

# CloudFront only accepts certificates from us-east-1. A regional API Gateway
# domain only accepts certificates from its own region. Both rules are absolute.
provider "aws" {
  alias   = "us_east_1"
  region  = "us-east-1"
  profile = var.profile

  default_tags {
    tags = {
      Project = "pinkha"
      Managed = "terraform"
    }
  }
}

data "aws_caller_identity" "current" {}

locals {
  name = "pinkha"
}
