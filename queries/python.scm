[(true) (false)] @boolean

(class_definition name: (identifier) @type)

(decorator (identifier) @attribute)

(parameters (identifier) @variable.parameter)
(typed_parameter (identifier) @variable.parameter)
(default_parameter name: (identifier) @variable.parameter)
(typed_default_parameter name: (identifier) @variable.parameter)
(lambda_parameters (identifier) @variable.parameter)
(keyword_argument name: (identifier) @variable.parameter)

(call function: (attribute attribute: (identifier) @function.method))

(generic_type (identifier) @type)

(decorator "@" @attribute)

(parameters (list_splat_pattern (identifier) @variable.parameter))
(parameters (dictionary_splat_pattern (identifier) @variable.parameter))
