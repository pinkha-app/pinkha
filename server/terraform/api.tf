# The publishing API: one Lambda behind an API Gateway HTTP API.
#
# It never carries page bytes. It checks the page's capability token, then
# hands out presigned S3 URLs; the app uploads straight to the bucket.
#
# API Gateway and not a Lambda Function URL: this AWS account refuses anonymous
# Function URLs (see notion-proxy's notes). For the same reason the MCP server of
# phase 6 will answer plain JSON, never a stream.
#
# Everything here is created only once `api_zip` points at a build of server/.

locals {
  api_on        = var.api_zip == "" ? 0 : 1
  api_domain_on = var.api_zip != "" && var.api_domain != "" ? 1 : 0
}

# One table, keys prefixed by kind (utilities/docs/PUBLISH-API.md § 9):
#   page#<id>       SHA-256 of the capability token (never the token), manifest
#   key#<key id>    App Attest public key, counter, quota counters
#   challenge#<c>   a single-use attestation challenge, expired by TTL
#   quota#global    bytes and objects stored, the hard cap of the bill
resource "aws_dynamodb_table" "pages" {
  name         = "${local.name}-pages"
  billing_mode = "PAY_PER_REQUEST"
  hash_key     = "pk"

  attribute {
    name = "pk"
    type = "S"
  }

  # Epoch seconds. DynamoDB deletes expired challenges within a few days, so
  # the API also checks the expiry itself.
  ttl {
    attribute_name = "expires_at"
    enabled        = true
  }
}

resource "aws_iam_role" "api" {
  count = local.api_on
  name  = "${local.name}-api"
  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Service = "lambda.amazonaws.com" }
      Action    = "sts:AssumeRole"
    }]
  })
}

# A presigned URL carries the rights of whoever signed it, so these rights are
# the ceiling of what any upload can do: write or delete page objects, nothing
# else, and never read.
resource "aws_iam_role_policy" "api" {
  count = local.api_on
  name  = "${local.name}-api"
  role  = aws_iam_role.api[0].id
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      {
        Effect   = "Allow"
        Action   = ["s3:PutObject", "s3:DeleteObject"]
        Resource = "${aws_s3_bucket.pages.arn}/*"
      },
      {
        Effect   = "Allow"
        Action   = ["dynamodb:GetItem", "dynamodb:PutItem", "dynamodb:UpdateItem", "dynamodb:DeleteItem"]
        Resource = aws_dynamodb_table.pages.arn
      },
      {
        Effect   = "Allow"
        Action   = ["logs:CreateLogStream", "logs:PutLogEvents"]
        Resource = "${aws_cloudwatch_log_group.api[0].arn}:*"
      },
    ]
  })
}

# Fourteen days: enough to read an incident, too short to become a cost.
resource "aws_cloudwatch_log_group" "api" {
  count             = local.api_on
  name              = "/aws/lambda/${local.name}-api"
  retention_in_days = 14
}

resource "aws_lambda_function" "api" {
  count         = local.api_on
  function_name = "${local.name}-api"
  role          = aws_iam_role.api[0].arn
  filename      = var.api_zip
  handler       = "bootstrap"
  runtime       = "provided.al2023"
  architectures = ["arm64"]
  memory_size   = 128
  timeout       = 10

  environment {
    variables = {
      PAGES_BUCKET = aws_s3_bucket.pages.id
      PAGES_TABLE  = aws_dynamodb_table.pages.name
      PAGES_HOST   = var.pages_domain != "" ? var.pages_domain : aws_cloudfront_distribution.pages.domain_name
    }
  }

  # Code is shipped by `cargo lambda deploy`, not by Terraform: an apply from a
  # workstation must never put back whatever zip lies in the local folder.
  lifecycle {
    ignore_changes = [filename, source_code_hash]
  }

  depends_on = [aws_cloudwatch_log_group.api]
}

resource "aws_apigatewayv2_api" "api" {
  count         = local.api_on
  name          = "${local.name}-api"
  protocol_type = "HTTP"
}

resource "aws_apigatewayv2_integration" "api" {
  count                  = local.api_on
  api_id                 = aws_apigatewayv2_api.api[0].id
  integration_type       = "AWS_PROXY"
  integration_uri        = aws_lambda_function.api[0].invoke_arn
  payload_format_version = "2.0"
}

resource "aws_apigatewayv2_route" "api" {
  count     = local.api_on
  api_id    = aws_apigatewayv2_api.api[0].id
  route_key = "$default"
  target    = "integrations/${aws_apigatewayv2_integration.api[0].id}"
}

# The throttle is the worst-case bill: at most rate × seconds in a month
# requests can ever reach the Lambda, whatever an attacker sends.
resource "aws_apigatewayv2_stage" "api" {
  count       = local.api_on
  api_id      = aws_apigatewayv2_api.api[0].id
  name        = "$default"
  auto_deploy = true

  default_route_settings {
    throttling_rate_limit  = var.api_rate_limit
    throttling_burst_limit = var.api_burst_limit
  }
}

resource "aws_lambda_permission" "api" {
  count         = local.api_on
  statement_id  = "AllowApiGateway"
  action        = "lambda:InvokeFunction"
  function_name = aws_lambda_function.api[0].function_name
  principal     = "apigateway.amazonaws.com"
  source_arn    = "${aws_apigatewayv2_api.api[0].execution_arn}/*/*"
}

# Regional domain: its certificate lives in the API's region, not us-east-1.
resource "aws_acm_certificate" "api" {
  count             = local.api_domain_on
  domain_name       = var.api_domain
  validation_method = "DNS"

  lifecycle {
    create_before_destroy = true
  }
}

resource "aws_acm_certificate_validation" "api" {
  count           = local.api_domain_on
  certificate_arn = aws_acm_certificate.api[0].arn

  timeouts {
    create = "20m"
  }
}

resource "aws_apigatewayv2_domain_name" "api" {
  count       = local.api_domain_on
  domain_name = var.api_domain

  domain_name_configuration {
    certificate_arn = aws_acm_certificate_validation.api[0].certificate_arn
    endpoint_type   = "REGIONAL"
    security_policy = "TLS_1_2"
  }
}

resource "aws_apigatewayv2_api_mapping" "api" {
  count       = local.api_domain_on
  api_id      = aws_apigatewayv2_api.api[0].id
  domain_name = aws_apigatewayv2_domain_name.api[0].id
  stage       = aws_apigatewayv2_stage.api[0].id
}
