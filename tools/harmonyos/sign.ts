import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';

const config = Bun.argv[2];
const profile = 'build-profile.json5';

function readProfile() {
	return Bun.JSON5.parse(readFileSync(profile, 'utf8'));
}

mkdirSync(dirname(config), { recursive: true, mode: 0o700 });
if (await Bun.file(config).exists()) {
	const signing = JSON.parse(readFileSync(config, 'utf8'));
	const project = readProfile();
	project.app.signingConfigs = [signing];
	project.app.products[0].signingConfig = signing.name;
	writeFileSync(profile, JSON.stringify(project, null, 2));
} else {
	const result = Bun.spawnSync(['devecocli', 'signature', 'generate', '--product', 'default'], {
		stdio: ['inherit', 'inherit', 'inherit'],
	});
	if (!result.success) process.exit(1);
	const [signing] = readProfile().app.signingConfigs;
	writeFileSync('../pending-signing.json', JSON.stringify(signing), { flag: 'wx', mode: 0o600 });
}
