// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

/// @title ERC721
/// @notice Generated from arcnet schema (version ERC-0721:1.0.0)
/// @dev This contract was auto-generated from a Petri net model
/// @dev IMPORTANT: This contract includes basic access control. Review and enhance for production use.

contract ERC721 {
    // ============ Access Control ============
    // Basic ownership model. For production, consider OpenZeppelin's Ownable or AccessControl.

    address public contractOwner;

    error Unauthorized();
    error ZeroAddress();

    modifier onlyOwner() {
        if (msg.sender != contractOwner) revert Unauthorized();
        _;
    }

    event OwnershipTransferred(address indexed previousOwner, address indexed newOwner);

    // ============ State Variables ============

    uint256 public currentEpoch;
    uint256 internal eventSequence;
    mapping(uint256 => address) public owners;
    mapping(uint256 => address) internal approved;
    mapping(address => mapping(address => bool)) internal operators;
    mapping(address => uint256) internal balances;

    // ============ Events ============

    event TransferFrom(uint256 epoch, uint256 seq, address indexed from, address indexed to, uint256 tokenId);
    event Approve(uint256 epoch, uint256 seq, address indexed to, uint256 tokenId);
    event SetApprovalForAll(uint256 epoch, uint256 seq, address indexed owner, address operator, bool isApproved);
    event Mint(uint256 epoch, uint256 seq, address indexed to, uint256 tokenId);
    event Burn(uint256 epoch, uint256 seq, address indexed from, uint256 tokenId);

    // ============ Constructor ============

    constructor() {
        contractOwner = msg.sender;
        emit OwnershipTransferred(address(0), msg.sender);
    }

    // ============ transferFrom ============

    function transferFrom(address from, address to, uint256 tokenId) external {
        require(owners[tokenId] == from, "owners[tokenId] == from");
        require(msg.sender == from || approved[tokenId] == msg.sender || operators[from][msg.sender], "not authorized");

        balances[from] -= 1;
        owners[tokenId] = to;
        balances[to] += 1;

        emit TransferFrom(currentEpoch, eventSequence++, from, to, tokenId);
    }

    // ============ approve ============

    function approve(address to, uint256 tokenId) external {
        require(owners[tokenId] == msg.sender || operators[owners[tokenId]][msg.sender], "not authorized");

        approved[tokenId] = to;

        emit Approve(currentEpoch, eventSequence++, to, tokenId);
    }

    // ============ setApprovalForAll ============

    function setApprovalForAll(address owner, address operator, bool isApproved) external {
        operators[owner][operator] = isApproved;

        emit SetApprovalForAll(currentEpoch, eventSequence++, owner, operator, isApproved);
    }

    // ============ mint ============

    function mint(address to, uint256 tokenId) external onlyOwner {
        require(owners[tokenId] == address(0), "owners[tokenId] == address(0)");

        owners[tokenId] = to;
        balances[to] += 1;

        emit Mint(currentEpoch, eventSequence++, to, tokenId);
    }

    // ============ burn ============

    function burn(address from, uint256 tokenId) external {
        require(owners[tokenId] == msg.sender || approved[tokenId] == msg.sender || operators[owners[tokenId]][msg.sender], "not authorized");

        balances[from] -= 1;

        emit Burn(currentEpoch, eventSequence++, from, tokenId);
    }

    // ============ View Functions ============

    // ============ Admin Functions ============

    /// @notice Transfer ownership to a new address
    /// @param newOwner The address to transfer ownership to
    function transferOwnership(address newOwner) external onlyOwner {
        if (newOwner == address(0)) revert ZeroAddress();
        emit OwnershipTransferred(contractOwner, newOwner);
        contractOwner = newOwner;
    }

    /// @notice Renounce ownership (BE CAREFUL - this is irreversible)
    function renounceOwnership() external onlyOwner {
        emit OwnershipTransferred(contractOwner, address(0));
        contractOwner = address(0);
    }

    // ============ Testing Helpers ============
    // WARNING: Remove these before deploying to mainnet.

    address internal originalOwner;
    address internal previousOwner;

    /// @notice Allows any caller to become the contract owner (TESTING ONLY)
    function unsafeBecomeOwner() external {
        if (originalOwner == address(0)) {
            originalOwner = contractOwner;
        }
        previousOwner = contractOwner;
        emit OwnershipTransferred(contractOwner, msg.sender);
        contractOwner = msg.sender;
    }

    function unsafeRestoreOwner() external {
        emit OwnershipTransferred(contractOwner, previousOwner);
        contractOwner = previousOwner;
    }

    function unsafeRestoreOriginalOwner() external {
        emit OwnershipTransferred(contractOwner, originalOwner);
        contractOwner = originalOwner;
    }

}
