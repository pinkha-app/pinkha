# Published pages: a private bucket behind CloudFront.
#
# A page is one object whose key is its id, served at /<id>; its images sit
# under /<id>/. The app renders the HTML in Rust and uploads it with a
# presigned URL obtained from the API (api.tf). Nothing reaches the bucket
# through the Lambda.

locals {
  pages_on     = var.pages_domain == "" ? 0 : 1
  pages_bucket = "${local.name}-pages-${data.aws_caller_identity.current.account_id}"
}

resource "aws_s3_bucket" "pages" {
  bucket = local.pages_bucket
}

resource "aws_s3_bucket_public_access_block" "pages" {
  bucket                  = aws_s3_bucket.pages.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

# GetObject only, never ListBucket. With ListBucket, a request for "/" would
# return the bucket listing, i.e. the id of every unlisted page.
resource "aws_s3_bucket_policy" "pages" {
  bucket = aws_s3_bucket.pages.id
  policy = jsonencode({
    Version = "2012-10-17"
    Statement = [{
      Effect    = "Allow"
      Principal = { Service = "cloudfront.amazonaws.com" }
      Action    = "s3:GetObject"
      Resource  = "${aws_s3_bucket.pages.arn}/*"
      Condition = {
        StringEquals = { "AWS:SourceArn" = aws_cloudfront_distribution.pages.arn }
      }
    }]
  })
  depends_on = [aws_s3_bucket_public_access_block.pages]
}

# Without ListBucket, S3 answers 403 for a missing key; the distribution maps it
# to this page with a 404 status.
resource "aws_s3_object" "not_found" {
  bucket        = aws_s3_bucket.pages.id
  key           = "404"
  content_type  = "text/html; charset=utf-8"
  cache_control = "max-age=60"
  content       = <<-HTML
    <!doctype html>
    <html lang="en"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width">
    <meta name="color-scheme" content="dark light">
    <title>Page not found</title>
    <style>body{font:18px/1.5 -apple-system,system-ui,sans-serif;max-width:32rem;margin:20vh auto;padding:0 1.5rem}</style>
    <h1>This page is not published.</h1>
    <p>It may have been unpublished by its author.</p>
    </html>
  HTML
}

resource "aws_cloudfront_origin_access_control" "pages" {
  name                              = "${local.name}-pages"
  origin_access_control_origin_type = "s3"
  signing_behavior                  = "always"
  signing_protocol                  = "sigv4"
}

# Five minutes: an update or an unpublish shows within that delay, without
# paying for invalidations.
resource "aws_cloudfront_cache_policy" "pages" {
  name        = "${local.name}-pages"
  min_ttl     = 0
  default_ttl = 300
  max_ttl     = 3600

  parameters_in_cache_key_and_forwarded_to_origin {
    enable_accept_encoding_brotli = true
    enable_accept_encoding_gzip   = true
    cookies_config { cookie_behavior = "none" }
    headers_config { header_behavior = "none" }
    query_strings_config { query_string_behavior = "none" }
  }
}

# The compensations for serving user content on a pinkha.app subdomain
# (PINKHA-CLOUD.md § 6): no script can run, nothing can frame the page.
resource "aws_cloudfront_response_headers_policy" "pages" {
  name = "${local.name}-pages"

  security_headers_config {
    content_security_policy {
      # default-src 'none' covers script-src: no JavaScript, inline or not.
      # Inline styles stay allowed: text colours are written as <span style>.
      content_security_policy = "default-src 'none'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
      override                = true
    }
    strict_transport_security {
      access_control_max_age_sec = 63072000
      include_subdomains         = false
      preload                    = false
      override                   = true
    }
    content_type_options { override = true }
    frame_options {
      frame_option = "DENY"
      override     = true
    }
    referrer_policy {
      referrer_policy = "strict-origin-when-cross-origin"
      override        = true
    }
  }
}

resource "aws_acm_certificate" "pages" {
  count             = local.pages_on
  provider          = aws.us_east_1
  domain_name       = var.pages_domain
  validation_method = "DNS"

  lifecycle {
    create_before_destroy = true
  }
}

# DNS is at Cloudflare, outside Terraform: this waits for the records printed
# by the `pages_dns` output to be added by hand.
resource "aws_acm_certificate_validation" "pages" {
  count           = local.pages_on
  provider        = aws.us_east_1
  certificate_arn = aws_acm_certificate.pages[0].arn

  timeouts {
    create = "20m"
  }
}

resource "aws_cloudfront_distribution" "pages" {
  enabled         = true
  is_ipv6_enabled = true
  comment         = "Pinkha — published pages"
  aliases         = local.pages_on == 1 ? [var.pages_domain] : []
  price_class     = "PriceClass_100"

  origin {
    origin_id                = "pages"
    domain_name              = aws_s3_bucket.pages.bucket_regional_domain_name
    origin_access_control_id = aws_cloudfront_origin_access_control.pages.id
  }

  default_cache_behavior {
    target_origin_id           = "pages"
    viewer_protocol_policy     = "redirect-to-https"
    allowed_methods            = ["GET", "HEAD"]
    cached_methods             = ["GET", "HEAD"]
    cache_policy_id            = aws_cloudfront_cache_policy.pages.id
    response_headers_policy_id = aws_cloudfront_response_headers_policy.pages.id
    compress                   = true
  }

  custom_error_response {
    error_code            = 403
    response_code         = 404
    response_page_path    = "/404"
    error_caching_min_ttl = 60
  }

  restrictions {
    geo_restriction { restriction_type = "none" }
  }

  viewer_certificate {
    cloudfront_default_certificate = local.pages_on == 0
    acm_certificate_arn            = local.pages_on == 1 ? aws_acm_certificate_validation.pages[0].certificate_arn : null
    ssl_support_method             = local.pages_on == 1 ? "sni-only" : null
    minimum_protocol_version       = local.pages_on == 1 ? "TLSv1.2_2021" : "TLSv1"
  }
}
