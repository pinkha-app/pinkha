# DNS lives at Cloudflare, outside Terraform. These outputs are the records to
# add there by hand. All of them DNS only (grey cloud): Cloudflare's proxy would
# present its own certificate and break both CloudFront and API Gateway.

output "pages_address" {
  value = var.pages_domain != "" ? "https://${var.pages_domain}" : "https://${aws_cloudfront_distribution.pages.domain_name}"
}

output "pages_dns" {
  description = "Certificate validation, then the CNAME for the pages host. Grey cloud."
  value = local.pages_on == 0 ? [] : concat(
    [for o in aws_acm_certificate.pages[0].domain_validation_options : {
      type  = o.resource_record_type
      name  = o.resource_record_name
      value = o.resource_record_value
    }],
    [{
      type  = "CNAME"
      name  = var.pages_domain
      value = aws_cloudfront_distribution.pages.domain_name
    }],
  )
}

output "api_address" {
  value = local.api_on == 0 ? null : (
    local.api_domain_on == 1 ? "https://${var.api_domain}" : aws_apigatewayv2_api.api[0].api_endpoint
  )
}

output "api_dns" {
  description = "Certificate validation, then the CNAME for the API host. Grey cloud."
  value = local.api_domain_on == 0 ? [] : concat(
    [for o in aws_acm_certificate.api[0].domain_validation_options : {
      type  = o.resource_record_type
      name  = o.resource_record_name
      value = o.resource_record_value
    }],
    [{
      type  = "CNAME"
      name  = var.api_domain
      value = aws_apigatewayv2_domain_name.api[0].domain_name_configuration[0].target_domain_name
    }],
  )
}
