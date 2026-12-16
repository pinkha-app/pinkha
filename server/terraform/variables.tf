variable "region" {
  type = string
  # Paris: users' notes fall under the GDPR, and ONT already lives here.
  default = "eu-west-3"
}

variable "profile" {
  type    = string
  default = "default"
}

variable "pages_domain" {
  type        = string
  description = "Host of the published pages, e.g. pages.pinkha.app. Empty = served on the *.cloudfront.net address only."
  default     = ""
}

variable "api_domain" {
  type        = string
  description = "Host of the publishing API, e.g. api.pinkha.app. Empty = execute-api address only."
  default     = ""
}

variable "api_zip" {
  type        = string
  description = "Path to the cargo-lambda zip of the server. Empty = the API is not created (pages infrastructure only)."
  default     = ""
}

variable "api_rate_limit" {
  type        = number
  description = "Requests per second, all users together. Bounds the worst-case bill of the API."
  default     = 2
}

variable "api_burst_limit" {
  type    = number
  default = 5
}

variable "budget_limit_usd" {
  type    = string
  default = "5"
}

variable "alert_email" {
  type        = string
  description = "Where the budget alert goes. Set in the gitignored terraform.tfvars, never in the repository."
}
