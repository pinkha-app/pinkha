# The alert counts Pinkha alone. The account is shared with ONT, whose own
# budget (ont-site-garde) watches the whole account.
#
# Cost allocation tags only reach the billing data once activated, and only
# from that day on: the budget stays blind to anything spent before.
resource "aws_ce_cost_allocation_tag" "project" {
  tag_key = "Project"
  status  = "Active"
}

resource "aws_budgets_budget" "pinkha" {
  name         = "${local.name}-guard"
  budget_type  = "COST"
  limit_amount = var.budget_limit_usd
  limit_unit   = "USD"
  time_unit    = "MONTHLY"

  cost_filter {
    name   = "TagKeyValue"
    values = ["user:Project$pinkha"]
  }

  # FORECASTED warns while the trend is climbing; ACTUAL confirms it happened.
  notification {
    comparison_operator        = "GREATER_THAN"
    threshold                  = 100
    threshold_type             = "PERCENTAGE"
    notification_type          = "FORECASTED"
    subscriber_email_addresses = [var.alert_email]
  }

  notification {
    comparison_operator        = "GREATER_THAN"
    threshold                  = 100
    threshold_type             = "PERCENTAGE"
    notification_type          = "ACTUAL"
    subscriber_email_addresses = [var.alert_email]
  }
}
