-- Records the managed provider scope, never the credential itself.
ALTER TABLE client_direct_modes ADD COLUMN auth_slot TEXT;
