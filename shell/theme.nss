// Omega context menu theme for Nilesoft Shell (replaces imports/theme.nss; original kept as theme.nss.omega-backup)
// Same tokens as the island: near-black acrylic, hairline stroke, rounded plates, Apple-blue accents.
theme
{
	name = "modern"
	view = view.compact
	dark = true

	background
	{
		color = #0a0a0b
		opacity = 92
		effect = [3, #050505, 86]
	}

	border
	{
		enabled = true
		size = 1
		color = #ffffff
		opacity = 12
		radius = 12
		padding = [4, 5]
	}

	shadow
	{
		enabled = true
		size = 16
		color = #000000
		opacity = 55
		offset = 6
	}

	font
	{
		name = "Segoe UI Variable Text"
		size = 13
		weight = 5
	}

	item
	{
		radius = 3
		prefix = 1
		padding = [10, 6]
		margin = [4, 1]
		text
		{
			normal = #f5f5f7
			normal.disabled = #4d4d52
			select = #ffffff
			select.disabled = #4d4d52
		}
		back
		{
			select = #1affffff
			select.disabled = #00000000
		}
	}

	separator
	{
		size = 1
		color = #ffffff
		opacity = 9
		margin = [10, 4]
	}

	symbol
	{
		normal = #8e8e93
		select = #0a84ff
	}

	image
	{
		enabled = true
		color = [#f5f5f7, #0a84ff, #0a0a0b]
		gap = 10
		align = 2
	}
}
