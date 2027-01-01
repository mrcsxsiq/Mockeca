# frozen_string_literal: true

# What every pull request has to meet; the rules and their tests are in scripts/.
require File.expand_path('scripts/pr_rules', Dir.pwd)

result = PrRules.check(
  title: github.pr_title,
  body: github.pr_body.to_s,
  files: git.modified_files.to_a + git.added_files.to_a + git.deleted_files.to_a,
  base: github.branch_for_base,
  head: github.branch_for_head,
  own: github.pr_json['head']['repo']&.[]('full_name') == github.pr_json['base']['repo']['full_name']
)

# Also printed as annotations: a pull request from a fork gets a read-only token and no comment.
result.errors.each do |message|
  $stdout.write("::error::#{message}\n")
  failure message
end
result.warnings.each do |message|
  $stdout.write("::warning::#{message}\n")
  warn message
end
