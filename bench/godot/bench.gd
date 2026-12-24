extends Node3D
# The same scene as Flint's valley: ground, four ground pictures, crates, ball, wall, player.
const N := 512
const CELL := 2.0
const HALF := 512.0
var hills := FastNoiseLite.new()
var ridges := FastNoiseLite.new()
var heights := PackedFloat32Array()

func raw(x: float, z: float) -> float:
	var h := 8.0 + hills.get_noise_2d(x, z) * 26.0
	h += pow(maxf(ridges.get_noise_2d(x, z), 0.0), 1.5) * 110.0
	h = lerpf(-1.1, h, smoothstep(7.0, 60.0, absf(x - (sin(z * 0.008) * 90.0 + sin(z * 0.023) * 22.0))))
	return h + smoothstep(0.82, 1.0, maxf(absf(x), absf(z)) / HALF) * 90.0

func _ready() -> void:
	hills.seed = 7
	hills.frequency = 0.0055
	ridges.seed = 21
	ridges.frequency = 0.003
	var verts := PackedVector3Array()
	var uvs := PackedVector2Array()
	for j in N + 1:
		for i in N + 1:
			var x := i * CELL - HALF
			var z := j * CELL - HALF
			verts.append(Vector3(x, raw(x, z), z))
			uvs.append(Vector2(x, z) / 6.0)
	var index := PackedInt32Array()
	var w := N + 1
	for j in N:
		for i in N:
			var a := j * w + i
			index.append_array([a, a + 1, a + w, a + 1, a + w + 1, a + w])
	var arrays := []
	arrays.resize(Mesh.ARRAY_MAX)
	arrays[Mesh.ARRAY_VERTEX] = verts
	arrays[Mesh.ARRAY_TEX_UV] = uvs
	arrays[Mesh.ARRAY_INDEX] = index
	var mesh := ArrayMesh.new()
	mesh.add_surface_from_arrays(Mesh.PRIMITIVE_TRIANGLES, arrays)
	var textures := []
	var pictures := ProjectSettings.globalize_path("res://").path_join("../../examples/valley/textures")
	for layer in ["moss", "rock", "sand", "snow"]:
		var img := Image.load_from_file(pictures.path_join("%s_color.jpg" % layer))
		img.resize(1024, 1024)
		img.generate_mipmaps()
		textures.append(ImageTexture.create_from_image(img))
	var material := StandardMaterial3D.new()
	material.albedo_texture = textures[0]
	set_meta("textures", textures)
	mesh.surface_set_material(0, material)
	var ground := MeshInstance3D.new()
	ground.mesh = mesh
	add_child(ground)
	var body := StaticBody3D.new()
	var shape := CollisionShape3D.new()
	shape.shape = mesh.create_trimesh_shape()
	body.add_child(shape)
	add_child(body)
	for i in 6:
		var crate := RigidBody3D.new()
		var look := MeshInstance3D.new()
		var box := BoxMesh.new()
		box.size = Vector3.ONE * 0.7
		look.mesh = box
		crate.add_child(look)
		var hit := CollisionShape3D.new()
		var solid := BoxShape3D.new()
		solid.size = box.size
		hit.shape = solid
		crate.add_child(hit)
		crate.position = Vector3(-200.8 + i % 3 * 0.8, raw(-200, 144) + 0.4 + int(i / 3) * 0.72, 144)
		add_child(crate)
	var camera := Camera3D.new()
	camera.position = Vector3(-200, raw(-200, 139) + 3.0, 134)
	add_child(camera)
	camera.look_at(Vector3(-200, raw(-200, 144), 145))
	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-50, 130, 0)
	sun.shadow_enabled = true
	sun.directional_shadow_max_distance = 40.0
	add_child(sun)
	print("scene built: %d vertices" % verts.size())
